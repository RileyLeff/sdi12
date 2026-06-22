# ESP32-S3 Firmware

Flashable SDI-12 bring-up firmware for ESP32-S3-WROOM-1 development boards.

ESP32-S3 builds require the Espressif Rust toolchain. Always pass the explicit
ESP target when building flashable firmware; otherwise Cargo may build the host
fallback binary, leaving the last ESP ELF stale.

## Build

```sh
. ~/export-esp.sh
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-gpio
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-gpio
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-tx
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-uart-rx
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-rmt-tx
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-rx
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-rmt-rx
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-rx-async
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-rmt-rx-async
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin rmt-tx-line-probe
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-uart-window-probe
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin rmt-response-probe
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin rmt-rx-edge-probe
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin uart-listen-probe
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin line-level-probe
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin uart-rx-probe
```

## Pins

The GPIO recorder and sensor binaries currently use GPIO4 as the SDI-12 data pin
with active-high spacing and input release. The preflight binaries target-check
UART/RMT configuration and evidence logging without running a real SDI-12 bus.

The RMT-TX recorder and sensor binaries use GPIO4 as the RMT transmit pin and
GPIO5 as a separate receive/detect tap. For the owned-board harness, connect
GPIO4 through a 1 kOhm series resistor to the shared data node, connect GPIO5 to
the same shared node as a high-impedance receive tap, bias the shared node to
3V3 with a 4.7 kOhm pull-up, and share ground. The RMT output is configured
open-drain with high/marking idle. This avoids unsafe pin sharing while giving
RMT ownership of the outbound waveform and GPIO ownership of receive timing.

`recorder-rmt-uart-rx` uses the same GPIO4 RMT transmit wiring, but listens with
UART1 RX on GPIO5 instead of the GPIO bitbang receiver. This is useful as a
recorder/logger robustness path under interrupt load because UART can surface
byte-level parity and framing diagnostics. It passed owned-board smoke on June
11, 2026.

`RMT-TX + GPIO-RX` remains the simplest RMT-assisted ESP path: RMT owns
outbound waveform timing, while the generic GPIO receiver handles break, idle,
command byte sampling, and line-release visibility through the separate GPIO5
tap. `RMT-TX + RMT-RX` is now the precision ESP32-S3 path on the owned-board
harness, subject to the local streaming `esp-hal` patch caveat.

`recorder-rmt-rx` and `sensor-rmt-rx` use streaming ESP RMT RX on GPIO5 with
the shared `EdgeDecoder`. `recorder-rmt-rx-async` and `sensor-rmt-rx-async`
exercise the same composed RMT-TX/RMT-RX bus through `esp-rtos` and Embassy
time. The streaming RX support currently depends on the repo-local
`third_party/esp-hal-1.1.1` patch, which drains finite RMT buffers at threshold,
end, error, and observed write-pointer progress. On June 22, 2026, the RMT/RMT
blocking pair and the async pair completed repeated full owned-board protocol
smokes, including no-break data collection, metadata, high-volume ASCII,
high-volume binary, and frame-mode switching. The async pair passed a five
minute, sixteen-round smoke after tightening the transmit-complete to
receive-arm boundary.

`rmt-rx-edge-probe` remains useful as a passive capture/debug tool. It prints
raw pulse durations and feeds them into the shared `EdgeDecoder` in both ASCII
7E1 and binary 8N1 modes.

For the YEJMKJ ESP32-S3-WROOM-1 board, use the native USB/JTAG `USB` connector
for flashing and logs. The CH34x-style `COM` connector can enumerate, but it did
not reliably flash app images during the first bench run.

## Owned-Board GPIO Smoke

On June 10, 2026, two ESP32-S3-WROOM-1 boards completed the full recorder smoke
over GPIO4 using the GPIO bitbang adapter. Each GPIO4 pin connected through a
1 kOhm series resistor to a shared data node; the shared node used a 4.7 kOhm
pulldown to common ground. This is an owned-board protocol harness. Voltage,
power, protection, and field-interface-circuit design are downstream hardware
integration concerns, not requirements for marking the Rust protocol path
complete.

The recorder smoke passed two full rounds with `attempted=9 succeeded=9
skipped=0`, covering address query, acknowledge active, identify, ordinary and
CRC measurement flows, continuous data, metadata, high-volume ASCII, and
high-volume binary frame switching. The evidence report may still say
`hardware evidence: INCOMPLETE` until protocol timing and release evidence are
attached, including measured break/mark intervals, bit periods, response
latency, inter-byte gaps, and line-release behavior.

## RMT-TX/GPIO-RX Smoke

`recorder-rmt-tx` and `sensor-rmt-tx` are the first ESP RMT-assisted firmware
paths. They keep receive, break detection, and idle detection on the generic
GPIO bitbang adapter through GPIO5, while all outbound break/mark/byte
waveforms are accumulated into RMT `PulseCode`s and transmitted on GPIO4.

On June 10, 2026, two ESP32-S3-WROOM-1 boards completed ten consecutive full
recorder-smoke rounds with `recorder-rmt-tx` talking to `sensor-rmt-tx` on the
rev B pull-up/open-drain harness. The smoke covered address query, acknowledge
active, identify, ordinary and CRC measurement flows, continuous data,
metadata, high-volume ASCII, and high-volume binary frame switching. This is an
owned-board protocol pass. Scope or logic-analyzer timing evidence is still
useful before calling the path hardware-complete: RMT idle state, break
duration, mark-before-command/response duration, bit periods, response latency,
inter-byte gaps, and release behavior.

On June 11, 2026, the same `RMT-TX + GPIO-RX` path was re-benched after the
receive-boundary refactor. It passed two full recorder-smoke rounds with
`attempted=9 succeeded=9 skipped=0`, again covering high-volume ASCII and
binary frame switching.

## RMT-TX/UART-RX Recorder

`recorder-rmt-uart-rx` composes RMT waveform generation with the ESP UART RX
FIFO/error path. The UART adapter maps parity, framing, glitch, and FIFO
overflow conditions into SDI-12 bus events so the recorder retry machinery can
distinguish garbled bytes from silence.

This path has target-build coverage for ESP32-S3 and shares the rev B wiring
above: GPIO4 through 1 kOhm to the shared node, GPIO5 as the UART RX tap, shared
4.7 kOhm pull-up to 3V3, and common ground. On June 11, 2026,
`recorder-rmt-uart-rx` passed two full smoke rounds against `sensor-rmt-tx` with
`attempted=9 succeeded=9 skipped=0`, including high-volume ASCII and binary
frame switching.

`uart-rx-probe` is a raw diagnostic for this path. It sends `?!` with RMT on
GPIO4, clears local UART echo/error state, and prints raw UART RX events from
GPIO5.

## Response-Path Recovery

Use this sequence after rewiring or bumping the bench harness. Replace the port
names with the two Espressif USB/JTAG serial devices shown by
`espflash board-info`.

First prove the response-direction wiring with a passive recorder-side tap. This
is intentionally simpler than a full transaction: one board emits `0\r\n` from
the real RMT response path, while the other samples GPIO5 without driving GPIO4.

```sh
espflash flash --port /dev/cu.usbmodem2101 target/xtensa-esp32s3-none-elf/release/rmt-response-probe
espflash flash --port /dev/cu.usbmodem201101 target/xtensa-esp32s3-none-elf/release/line-level-probe
espflash monitor --port /dev/cu.usbmodem2101
espflash monitor --port /dev/cu.usbmodem201101
```

The response probe should print `RMT response probe sent 0CRLF`. The recorder
line-level probe must show edges during the same 5-second sample windows. If it
reports `changes=0 final_state=marking`, keep fixing the response-direction
wiring: sensor GPIO4 must drive the shared node through its series resistor,
and recorder GPIO5 must tap that same node.

After the passive tap sees response edges, prove the full command/response
shared-node path with the sensor firmware and line probe:

```sh
espflash flash --port /dev/cu.usbmodem2101 target/xtensa-esp32s3-none-elf/release/sensor-rmt-tx
espflash flash --port /dev/cu.usbmodem201101 target/xtensa-esp32s3-none-elf/release/rmt-tx-line-probe
espflash monitor --port /dev/cu.usbmodem2101
espflash monitor --port /dev/cu.usbmodem201101
```

Reset both monitors with `Ctrl-R`. The sensor should log `rmt-tx sensor:
responded`, and the line probe should print response edges on recorder GPIO5
after transmitting `?!`. If the sensor responds but the probe reports
`changes=0`, keep fixing the response-direction wiring before running recorder
smokes.

After the line probe sees response edges, flash the known-good GPIO receive
recorder:

```sh
espflash flash --port /dev/cu.usbmodem201101 target/xtensa-esp32s3-none-elf/release/recorder-rmt-tx
espflash monitor --port /dev/cu.usbmodem201101
```

The expected full-smoke summary is `attempted=9 succeeded=9 skipped=0`. Once
that passes again on the current harness, flash `recorder-rmt-uart-rx` on the
same recorder-side board and repeat the monitor flow:

```sh
espflash flash --port /dev/cu.usbmodem201101 target/xtensa-esp32s3-none-elf/release/recorder-uart-window-probe
espflash monitor --port /dev/cu.usbmodem201101
espflash flash --port /dev/cu.usbmodem201101 target/xtensa-esp32s3-none-elf/release/recorder-rmt-uart-rx
espflash monitor --port /dev/cu.usbmodem201101
```

`recorder-uart-window-probe` should capture timestamped UART events after `?!`
with the same `EspRmtTxBus<EspUartRxBus>` stack as the recorder. Use
`uart-listen-probe` with `rmt-response-probe` only when the passive GPIO tap
sees edges but UART still reports timeouts.

## Full RMT RX Decision

Full ESP32-S3 RMT RX is promoted from probe-only to an owned-board protocol
path, with one important boundary: it relies on the repo-local streaming
`esp-hal` RMT patch until that API is upstreamed or replaced.

The June 22, 2026 streaming RX run proved the stateful capture lifecycle across
short ASCII, long ASCII, recorder command, and binary probes. It also proved
full recorder/sensor smokes for:

- blocking `recorder-rmt-rx` with blocking `sensor-rmt-rx`;
- async `recorder-rmt-rx-async` with blocking `sensor-rmt-rx`;
- blocking `recorder-rmt-rx` with async `sensor-rmt-rx-async`;
- async `recorder-rmt-rx-async` with async `sensor-rmt-rx-async`.

The async/async pair passed a five-minute, sixteen-round full smoke after
`AsyncEspRmtTxBus` was tightened so the SDI-12 task does not yield across the
transmit-complete to receive-arm boundary. RMT still owns waveform generation,
but the handoff is treated as timing-critical protocol work.

Before making field-compliance claims, capture independent timing/release
evidence for break duration, mark-before-command/response duration, bit periods,
response latency, inter-byte gaps, and line release on the target circuit. See
`docs/esp_rmt_completion.md` for the current completion gates.
