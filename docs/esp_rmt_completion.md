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
  frame switching. On June 11, 2026, the same path was re-benched after the
  receive-boundary refactor and passed two full recorder-smoke rounds with
  `attempted=9 succeeded=9 skipped=0`, again covering high-volume ASCII and
  binary.
- `RMT-TX/UART-RX` passed owned-board recorder smoke on June 11, 2026. It keeps
  RMT TX on GPIO4 and receives bytes through UART1 RX on GPIO5 so the recorder
  can see UART parity, framing, glitch, and FIFO overflow errors. The bench run
  passed two full rounds with `attempted=9 succeeded=9 skipped=0`, including
  high-volume ASCII and binary frame switching.
- `RMT-TX/RMT-RX` now passes owned-board ESP32-S3 protocol smoke through the
  repo-local streaming `esp-hal` RMT RX patch. On June 22, 2026, short ASCII,
  long ASCII, command, and binary probes preserved final bytes. Blocking
  `recorder-rmt-rx`/`sensor-rmt-rx`, mixed blocking/async pairs, and async
  `recorder-rmt-rx-async`/`sensor-rmt-rx-async` all passed full protocol
  smoke. The async/async pair completed a five-minute, sixteen-round smoke with
  `attempted=9 succeeded=9 skipped=0` on every round.
- `rmt-rx-edge-probe` remains a target-built passive capture/debug tool for
  inspecting raw RMT RX pulse codes and shared `EdgeDecoder` behavior.

## RMT RX Decision

Full ESP32-S3 RMT RX is promoted from probe-only to an owned-board protocol
path for this repository, with one explicit boundary: the working receive path
depends on the repo-local streaming `esp-hal` RMT patch until that API is
upstreamed, replaced, or otherwise reviewed as a maintained dependency.

The RMT RX hardware API is still fundamentally a pulse-capture API. The Rust
adapter owns the stateful capture lifecycle, finite-buffer policy, idle-end
threshold handling, semantic conversion from captured half-pulses to
marking/spacing runs, and integration with recorder/responder break, idle, and
frame-mode semantics. The shared `EdgeDecoder` is the protocol core; the local
HAL streaming transaction is the hardware drain mechanism that made final-byte
loss go away.

For this milestone, the ESP paths have complementary roles:

- `RMT-TX/GPIO-RX` remains the broadest, simplest owned-board RMT-assisted path.
- `RMT-TX/UART-RX` remains useful for recorder byte-level parity/framing
  diagnostics under interrupt load.
- `RMT-TX/RMT-RX` is now the premium ESP32-S3 protocol path for precise receive
  edge capture, subject to the local HAL patch caveat.
- `rmt-rx-edge-probe` remains the diagnostic tool for raw capture inspection.

Do not extend this claim to field electrical compliance or arbitrary ESP chips
without target validation. The owned-board claim covers the two ESP32-S3-WROOM-1
boards and rev B logic-level harness described in the evidence notes.

## Completion Gates

To mark the ESP RMT path complete for protocol behavior on the owned-board
harness:

1. Preserve the existing `RMT-TX/GPIO-RX` full recorder-smoke evidence and
   rerun it if hardware is available.
2. Run `recorder-rmt-uart-rx` against the known-good ESP sensor path and fix any
   protocol, framing, timeout, or logging bugs until it passes or reaches a
   documented hardware blocker. Status: passed two full smoke rounds on June
   11, 2026.
3. Capture timing/release evidence where possible: RMT idle state, break
   duration, mark-before-command and mark-before-response duration, bit periods,
   response latency, inter-byte gaps, and release behavior.
4. Keep host tests and ESP32-S3 target builds green for the adapter and firmware
   binaries.
5. Keep streaming RMT-RX in the regression set. Status: promoted after June 22,
   2026 probes and full blocking/async recorder/sensor smokes. Host tests now
   exercise the pure HAL reader accounting for hardware-offset windows,
   wraparound, and terminal end-marker discovery. Remaining work is
   upstream-quality review of the local HAL streaming transaction, especially
   the target-only interrupt status and debug-snapshot behavior, not basic
   owned-board protocol viability.
6. Keep this document, the adapter capability matrix, and platform validation
   notes aligned with the measured status.

Missing boards or missing scope/logic-analyzer access are valid stopping points
only for the hardware-evidence items. They should not block completing host
tests, target builds, documentation, or software fixes that do not require live
hardware.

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
6. Flash `recorder-rmt-rx`/`sensor-rmt-rx` and
   `recorder-rmt-rx-async`/`sensor-rmt-rx-async` when validating RMT RX
   lifecycle changes. Use `rmt-rx-edge-probe` only when raw pulse-code evidence
   is needed.
