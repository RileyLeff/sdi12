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
- `rmt-rx-edge-probe` target-builds for ESP32-S3. It captures RMT RX pulse
  codes on GPIO5, prints measured high/low durations, and feeds those runs into
  the shared `EdgeDecoder` in ASCII 7E1 and binary 8N1 modes. On June 11,
  2026, it captured real response and command waveforms, but the current probe
  lifecycle consistently dropped the final transmitted byte before idle. On
  June 20, 2026, the probe was retested against `rmt-response-probe` with four
  RMT RX memory blocks. `uart-listen-probe` decoded the same wire signal as
  `0x30 0x0d 0x0a`, proving the transmitter and wiring were good. RMT RX could
  decode `0\r\n` only when the hardware capture included the final LF spacing
  run. In steady state it still returned only seven pulse codes, omitting the
  final pulse code and decoding the last byte as `0x7a`. It is evidence
  tooling, not a validated production RMT RX adapter.

## RMT RX Decision

Full `esp-hal` RMT RX is in probe status for this milestone.

The RMT RX hardware API is a pulse-capture transaction API. A production-quality
SDI-12 adapter would need a stateful capture lifecycle, finite-buffer policy,
idle-end threshold handling, semantic conversion from captured half-pulses to
marking/spacing runs, and integration with responder break/idle semantics. The
existing edge decoder is the right protocol core for that, and the adapter now
has host tests for ESP RMT capture-end semantics. The current blocker is below
that layer: the safe `esp-hal` blocking RMT RX transaction can end without
returning the final data pulse code before terminal marking idle. That loss
cannot be reconstructed generally for arbitrary command, CRC, or binary bytes.

For this milestone, `RMT-TX/GPIO-RX` and `RMT-TX/UART-RX` are the preferred ESP
paths:

- RMT owns outbound break, mark, ASCII 7E1, and binary 8N1 waveform timing.
- GPIO RX keeps break and idle detection available through the generic semantic
  GPIO bus.
- UART RX can provide byte-level parity/framing diagnostics under interrupt
  load for recorder use.
- RMT RX plus `EdgeDecoder` is the candidate premium sensor/evidence path, but
  remains parked. The captures prove useful edge timing and show that terminal
  marking idle can complete a final stop bit when the final data run is present,
  but the steady-state final-pulse-code loss prevents complete
  command/response reception.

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
   documented hardware blocker. Status: passed two full smoke rounds on June
   11, 2026.
3. Capture timing/release evidence where possible: RMT idle state, break
   duration, mark-before-command and mark-before-response duration, bit periods,
   response latency, inter-byte gaps, and release behavior.
4. Keep host tests and ESP32-S3 target builds green for the adapter and firmware
   binaries.
5. Run `rmt-rx-edge-probe` against a transmitting counterpart and decide whether
   RMT-RX is promoted to a sensor-role adapter now or parked with evidence and a
   clear reason. Status: parked after June 11, 2026 captures dropped the final
   byte of response and command transmissions; reconfirmed on June 20, 2026 as
   final-pulse-code loss from the ESP RMT RX capture path, with UART proving the
   bytes were present on the wire.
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
6. Flash `rmt-rx-edge-probe` on the passive receiver side and run it against
   `rmt-response-probe`, `sensor-rmt-tx`, and at least one recorder command
   source to collect the RMT-RX promotion evidence.
