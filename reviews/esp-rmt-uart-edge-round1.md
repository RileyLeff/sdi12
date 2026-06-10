# ESP RMT/UART/Edge Review Round 1

Date: 2026-06-10

Scope:
- `sdi12-adapter-esp` RMT TX staging hardening.
- ESP UART RX tap support and `recorder-rmt-uart-rx` firmware.
- Pure edge-stream decoder foundation for future RMT RX.
- ESP validation docs.

Review panel:
- Gemini 3.1 Pro via Antigravity CLI: completed.
- Codex/GPT: degraded/unavailable. Local Codex CLI failed before reading the
  prompt with `unknown variant priority, expected fast or flex in service_tier`.
- Claude: intentionally excluded per Riley's review preference.

Validation before review:
- `cargo fmt`
- `cargo test -p sdi12-recorder -p sdi12-adapter-esp -p sdi12-adapter-gpio -p sdi12-bringup`
- `cargo test -p sdi12-recorder --features async`
- ESP32-S3 release target build for preflight, GPIO, RMT-TX/GPIO-RX,
  RMT-TX/UART-RX, and probe bins.

## Findings

### P1: RMT divider may be wrong

Reviewer claim: `tx_*_channel_config()` and `rx_break_detector_config()` use
`.with_clk_divider(1)`, which would be 80 MHz ticks if the RMT source remained
APB/default.

Disposition: false positive. Firmware constructs RMT with
`Rmt::new(peripherals.RMT, Rate::from_mhz(1))`; in `esp-hal 1.1.1`,
`Rmt::new` validates/configures the peripheral clock to the requested rate, and
the per-channel divider is applied relative to that source. Divider 1 is the
intended 1 MHz tick plan in this firmware configuration.

### P2: Long pending-drive delays can exceed one staging buffer

Reviewer claim: over-long active-drive delays are split into legal RMT halves,
but an active delay that needs more halves than the whole `SYMBOLS` buffer still
returned `BufferTooSmall` instead of chunking across flushes.

Disposition: fixed in follow-up patch. `EspRmtTxBus::delay` now routes pending
drive durations through chunked staging using
`rmt_max_state_ticks_for_symbols()`, flushing between chunks when needed.

### P2: Defensive flush-before-RX lacks direct target-wrapper test

Reviewer claim: pure encoder and edge decoder tests are strong, but
`EspRmtTxBus` itself is target-gated and lacks a direct fake-inner test proving
that reads/waits flush pending TX first.

Disposition: noted. The behavior is implemented in target-gated methods and
covered by target builds, but not directly host-tested because the wrapper owns
`esp_hal::rmt::Channel`. A future extraction of the staging/flush policy into a
pure helper would make this directly testable without ESP HAL types.

### P2: Module docs should label validation states explicitly

Reviewer claim: crate docs had a broad disclaimer but did not explicitly label
bench-passed RMT-TX/GPIO-RX, target-built RMT-TX/UART-RX, and foundation-only
edge decoding.

Disposition: fixed in follow-up patch. The module docs now list current
ESP32-S3 status by path.

## Validation After Fixes

- `cargo fmt`
- `cargo test -p sdi12-adapter-esp`
- ESP32-S3 release target build for `recorder-rmt-tx`,
  `recorder-rmt-uart-rx`, and `sensor-rmt-tx`.
