# ESP RMT RX Goal Round 1

Date: 2026-06-20

## Objective

Complete the ESP32-S3 RMT receive path if the owned-board evidence supports it,
or park it with a precise blocker after preserving all host-testable fixes.

## Bench Harness

- Sensor/transmitter candidate: `/dev/cu.usbmodem1101`
  - MAC: `64:e8:33:54:41:bc`
- Recorder/probe candidate: `/dev/cu.usbmodem201101`
  - MAC: `64:e8:33:54:4b:c0`
- GPIO4 on each board through 1 kOhm to the shared data node.
- GPIO5 on each board as a receive tap to the shared data node.
- Shared data node biased marking/high through 4.7 kOhm to 3V3.
- Common ground.

## Reconfirmed Passing Paths

- `sensor-rmt-tx` on `/dev/cu.usbmodem1101` plus `recorder-rmt-tx` on
  `/dev/cu.usbmodem201101` completed multiple full recorder-smoke rounds with
  `attempted=9 succeeded=9 skipped=0`.
- `sensor-rmt-tx` on `/dev/cu.usbmodem1101` plus `recorder-rmt-uart-rx` on
  `/dev/cu.usbmodem201101` completed multiple full recorder-smoke rounds with
  `attempted=9 succeeded=9 skipped=0`.
- Both smoke paths covered address query, identification, measurement, CRC
  measurement, continuous measurement, metadata, and high-volume ASCII/binary
  frame switching.

## RMT RX Evidence

`rmt-response-probe` transmitted `0\r\n` through the real sensor response path.
`uart-listen-probe` decoded the same GPIO5 wire signal as:

```text
byte 0x30 '0'
byte 0x0d
byte 0x0a
```

That control proved the transmitter, wiring, and receive tap were carrying the
final LF byte.

`rmt-rx-edge-probe` was then retested with four ESP RMT RX memory blocks. The
corrected probe now supplies a terminal marking-idle run to the shared
`EdgeDecoder`, which lets the decoder complete a final stop bit when the final
data run is present. One reset-adjacent capture produced eight pulse codes,
including the final LF spacing run, and decoded `0`, CR, LF.

Steady-state captures still returned only seven pulse codes. The final data
pulse code before terminal idle was absent, so the same decoder produced `0`,
CR, `0x7a` rather than `0`, CR, LF. This is not a decoder bug; the missing pulse
code cannot be reconstructed safely for arbitrary commands, CRC bytes, or binary
payloads.

## Decision

RMT-RX remains probe/evidence tooling for this milestone. It is not promoted to
a production ESP receive adapter.

The precise blocker is below the Rust protocol decoder: the safe `esp-hal`
blocking RMT RX transaction can end without returning the final data pulse code
before terminal marking idle. A production adapter needs lower-level or
streaming capture support, threshold/idle handling that exposes every pulse
code, and then full break/idle/command/response smoke evidence.

The preferred ESP32-S3 paths remain:

- `RMT-TX + GPIO-RX` for recorder and sensor bring-up.
- `RMT-TX + UART-RX` for recorder/logger robustness under interrupt load.
- `RMT-RX + EdgeDecoder` as a parked premium/evidence path until capture
  completeness is proven.

## Software Changes From This Round

- Added shared helpers to feed ESP RMT half-pulses into `EdgeDecoder`.
- Added capture-finish helper that supplies terminal marking idle while
  documenting that it cannot reconstruct a missing final data pulse.
- Added host regressions for:
  - terminal idle completing a final byte when the final data run is captured;
  - missing final pulse codes being non-reconstructable.
- Updated `rmt-rx-edge-probe` to use the shared helpers and four RMT RX memory
  blocks.
- Updated ESP docs, platform validation, and adapter capabilities to stop
  overclaiming RMT-RX.

## Follow-Up Required Before Promotion

- Investigate lower-level ESP RMT RX access or an `esp-hal` fix that guarantees
  the final pulse code is returned before terminal idle.
- Re-run the RMT-RX probe after that change against response and command
  sources.
- Only then add a production RMT-RX adapter and full protocol smoke bins.
