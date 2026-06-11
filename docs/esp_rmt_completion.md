# ESP RMT Completion Track

This note defines what "ESP RMT path complete" means for the current
SDI-12 Rust implementation.

The scope is protocol communication on the owned ESP32-S3 board-to-board
harness: break and mark timing, byte framing, frame-mode switching, response
timing, retry behavior, and line release. Voltage, power, protection, and
field-interface-circuit design are downstream hardware integration concerns and
are not part of the Rust protocol adapter completion claim.

## Current Status

- `RMT-TX/GPIO-RX` is the current known-good ESP RMT path. On June 10, 2026,
  two ESP32-S3-WROOM-1 boards completed ten consecutive full recorder-smoke
  rounds with `attempted=9 succeeded=9 skipped=0`, including high-volume binary
  frame switching.
- `RMT-TX/UART-RX` target-builds for ESP32-S3 and is ready for owned-board
  smoke validation. It keeps RMT TX on GPIO4 and receives bytes through UART1
  RX on GPIO5 so the recorder can see UART parity, framing, glitch, and FIFO
  overflow errors.
- A later June 10, 2026 bench attempt found the current physical harness was
  not suitable for UART RX validation: the RMT sensor logged responses, but the
  recorder-side GPIO5 tap saw no response edges in `rmt-tx-line-probe`, and the
  known-good `RMT-TX/GPIO-RX` recorder also failed with `NoResponse`. This does
  not invalidate the earlier passing RMT-TX/GPIO-RX evidence; it means the
  response-direction wiring must be restored before new RX-path evidence can be
  collected. The command direction was alive enough for the sensor to hear the
  recorder, so check both the sensor GPIO4 transmit branch and the recorder
  GPIO5 receive tap.
- `rmt-rx-edge-probe` target-builds for ESP32-S3. It captures RMT RX pulse
  codes on GPIO5, prints measured high/low durations, and feeds those runs into
  the shared `EdgeDecoder` in ASCII 7E1 and binary 8N1 modes. It is evidence
  tooling, not a validated production RMT RX adapter.

## RMT RX Decision

Full `esp-hal` RMT RX is in probe status for this milestone.

The RMT RX hardware API is a pulse-capture transaction API. A production-quality
SDI-12 adapter would need a stateful capture lifecycle, finite-buffer policy,
idle-end threshold handling, semantic conversion from captured half-pulses to
marking/spacing runs, and integration with responder break/idle semantics. The
existing edge decoder is the right protocol core for that, and
`rmt-rx-edge-probe` now supplies real hardware captures for the promotion
decision. The production adapter itself still needs bench evidence.

For this milestone, `RMT-TX/GPIO-RX` and `RMT-TX/UART-RX` are the preferred ESP
paths:

- RMT owns outbound break, mark, ASCII 7E1, and binary 8N1 waveform timing.
- GPIO RX keeps break and idle detection available through the generic semantic
  GPIO bus.
- UART RX can provide byte-level parity/framing diagnostics under interrupt
  load for recorder use.
- RMT RX plus `EdgeDecoder` is the candidate premium sensor/evidence path, but
  remains parked until captures prove useful command/response, break, idle, and
  high-volume behavior.

Promote full RMT RX only after `rmt-rx-edge-probe` captures show that the
stateful capture lifecycle can cover the protocol behavior cleanly and that it
adds robustness beyond the GPIO/UART receive paths.

## Completion Gates

To mark the ESP RMT path complete for protocol behavior on the owned-board
harness:

1. Preserve the existing `RMT-TX/GPIO-RX` full recorder-smoke evidence and
   rerun it if hardware is available.
2. Run `recorder-rmt-uart-rx` against the known-good ESP sensor path and fix any
   protocol, framing, timeout, or logging bugs until it passes or reaches a
   documented hardware blocker.
3. Capture timing/release evidence where possible: RMT idle state, break
   duration, mark-before-command and mark-before-response duration, bit periods,
   response latency, inter-byte gaps, and release behavior.
4. Keep host tests and ESP32-S3 target builds green for the adapter and firmware
   binaries.
5. Run `rmt-rx-edge-probe` against a transmitting counterpart and decide whether
   RMT-RX is promoted to a sensor-role adapter now or parked with evidence and a
   clear reason.
6. Keep this document, the adapter capability matrix, and platform validation
   notes aligned with the measured status.

Missing boards or missing scope/logic-analyzer access are valid stopping points
only for the hardware-evidence items. They should not block completing host
tests, target builds, documentation, or software fixes that do not require live
hardware.

Current hardware stopping point: restore the response-direction wiring. Sensor
GPIO4 must connect through its 1 kOhm series resistor to the shared data node,
and recorder GPIO5 must tap that same node. The expected quick check is
`rmt-tx-line-probe`: after it transmits `?!`, recorder GPIO5 should show
response edges from the sensor before either `recorder-rmt-tx` or
`recorder-rmt-uart-rx` can produce meaningful smoke evidence.

Bench recovery order:

1. Flash `sensor-rmt-tx` on the sensor-side board and `rmt-tx-line-probe` on the
   recorder-side board.
2. Reset both monitors. Require the sensor to log `responded` and the line
   probe to show response edges on recorder GPIO5.
3. Flash `recorder-rmt-tx` on the recorder-side board and require the full smoke
   summary `attempted=9 succeeded=9 skipped=0`.
4. Flash `recorder-rmt-uart-rx` on the same recorder-side board and require the
   same full smoke summary.
5. If UART RX fails only after the line probe and GPIO recorder pass, flash
   `uart-rx-probe` to inspect raw UART events from GPIO5.
6. Flash `rmt-rx-edge-probe` on the passive receiver side and run it against
   `rmt-response-probe`, `sensor-rmt-tx`, and at least one recorder command
   source to collect the RMT-RX promotion evidence.
