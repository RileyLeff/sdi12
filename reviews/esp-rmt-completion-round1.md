# ESP RMT Completion Round 1

Date: 2026-06-10

Claude was excluded per project review preference.

## Scope

- Clean ESP RMT completion wording so voltage, power, protection, and
  field-interface-circuit design are not treated as Rust protocol adapter
  requirements.
- Decide the full RMT RX milestone boundary.
- Rebuild and bench-check `RMT-TX/UART-RX` against the known ESP RMT sensor path
  where the current hardware harness allowed.

## Findings

- `RMT-TX/UART-RX` initially failed address query with repeated UART
  `ParityError`. The receiver tap was seeing stale local break/command state
  before the sensor response. `EspUartRxBus::flush` now clears latched UART RX
  errors and resets the RX FIFO; `EspRmtTxBus` requests that clear once after an
  outbound RMT transaction.
- The UART tap now owns a full `esp_hal::uart::Uart` instead of split
  `UartRx`, because the split RX `apply_config` path resets FIFO state but does
  not apply baud/data/parity changes. This makes `SetFrameMode` truthful for the
  ASCII 7E1 to binary 8N1 switch.
- After that fix, `RMT-TX/UART-RX` no longer reported stale parity errors, but
  failed with `NoResponse`.
- `uart-rx-probe` transmitted `?!` with RMT and timed out waiting for raw UART
  events on GPIO5.
- `rmt-tx-line-probe` transmitted the same `?!` and saw no response edges on
  recorder-side GPIO5.
- Re-running the previously known-good `RMT-TX/GPIO-RX` recorder on the same
  current wiring also failed with `NoResponse`, while the sensor log showed it
  was seeing commands and sending responses.

## Decision

The UART RX bench validation is paused on a hardware-evidence blocker: restore
the response-direction wiring before drawing further conclusions about
`RMT-TX/UART-RX`. Because the sensor heard commands, the command direction was
alive; the suspect path is sensor GPIO4 transmit-to-node and recorder GPIO5
receive tap-to-node.

Next bench order:

1. `sensor-rmt-tx` plus `rmt-tx-line-probe`; require response edges on recorder
   GPIO5.
2. `sensor-rmt-tx` plus `recorder-rmt-tx`; require `attempted=9 succeeded=9
   skipped=0`.
3. `sensor-rmt-tx` plus `recorder-rmt-uart-rx`; require the same full-smoke
   summary.
4. If only UART RX fails, use `uart-rx-probe` for raw UART events from GPIO5.

Full `esp-hal` RMT RX remains deferred. The host-tested edge decoder is the
right protocol foundation, but the current highest-value ESP receive paths are
GPIO RX and UART RX once the receive tap is physically observable again.

## Verification Run

- `cargo fmt`
- `cargo test -p sdi12-adapter-esp`
- ESP32-S3 release target builds for `recorder-rmt-tx`,
  `recorder-rmt-uart-rx`, `sensor-rmt-tx`, `uart-rx-probe`, and
  `rmt-tx-line-probe`
- `espflash board-info` confirmed two ESP32-S3-WROOM-1 boards:
  `64:e8:33:54:4b:c0` and `64:e8:33:54:41:bc`
