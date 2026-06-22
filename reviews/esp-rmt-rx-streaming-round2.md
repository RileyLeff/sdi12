# ESP RMT RX Streaming Round 2

Date: 2026-06-22

## Objective

Resume the ESP32-S3 RMT-RX goal after the earlier one-shot `esp-hal` RX path
proved lossy at terminal idle. This round focused on a local streaming
`esp-hal` patch, an `EspRmtRxBus + EdgeDecoder` adapter path, and owned-board
evidence that final bytes are preserved.

## Bench Harness

- Transmitter/sensor side: `/dev/cu.usbmodem1101`
  - MAC: `64:e8:33:54:41:bc`
- Recorder/probe side: `/dev/cu.usbmodem201101`
  - MAC: `64:e8:33:54:4b:c0`
- Wiring:
  - each board GPIO4 through 1 kOhm to the shared data node;
  - each board GPIO5 as a receive tap to the shared data node;
  - shared node biased marking/high through 4.7 kOhm to 3V3;
  - common ground.

## Software Changes Under Test

- Workspace patches `esp-hal 1.1.1` to `third_party/esp-hal-1.1.1`.
- Local `esp-hal` RMT adds `RxStreamingTransaction`, `RxStreamPoll`, and
  `RxStreamDebugSnapshot`.
- Local `esp-hal` RMT also adds an owned `AsyncRxStreamingTransaction` and
  `Channel<Async, Rx>::receive_streaming()` path that reuses the same streaming
  reader/final-drain accounting with the HAL's async interrupt waker.
- Streaming RMT RX drains pulse codes on threshold, end, error, and observed
  hardware write-pointer movement instead of waiting for only final idle.
- Final drains scan for the terminal end marker before falling back to hardware
  offset arithmetic, avoiding the earlier final-pulse loss.
- `EspRmtRxBus` now feeds streaming RMT pulse codes into the shared
  `EdgeDecoder`, with bounded `heapless` event/run queues and explicit
  decode/overflow errors.
- `AsyncEspRmtRxBus` exposes the RMT-RX/`EdgeDecoder` receive half behind the
  opt-in `sdi12-adapter-esp/async` feature. It implements async byte/event,
  break, and idle detection using RMT threshold/end/error wakeups plus explicit
  timeout handling. It is now backed by an ESP32-S3 async receive probe using
  `esp-rtos`/Embassy time.
- `AsyncEspRmtTxBus` mirrors the blocking composed RMT TX bus over
  `esp-hal`'s async RMT TX future and can compose with `AsyncEspRmtRxBus` as an
  `AsyncRecorderBus` or `AsyncResponderBus`.
- Firmware probes now include:
  - `recorder-rmt-rx-async`;
  - `sensor-rmt-rx-async`;
  - `rmt-rx-ascii-response-probe`;
  - `rmt-rx-async-ascii-response-probe`;
  - strengthened `rmt-rx-bus-probe` binary packet comparison;
  - `sensor-rmt-rx-command-probe`;
  - `sensor-rmt-rx` and `recorder-rmt-rx` full protocol smoke bins.

## Host And Target Builds

Passed:

```text
RUSTC_WRAPPER= cargo test -p sdi12-adapter-esp --features std,evidence
```

Passed after the async surface and golden trace timing update:

```text
RUSTC_WRAPPER= cargo test --workspace --all-features \
  --exclude sdi12-firmware-esp32-s3 \
  --exclude sdi12-firmware-rp-pico \
  --exclude sdi12-firmware-stm32-nucleo-h7s3l8
```

Passed:

```text
RUSTC_WRAPPER= cargo fmt --check
```

Passed:

```text
. ~/export-esp.sh &&
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check \
  -Z build-std=core --target xtensa-esp32s3-none-elf \
  -p sdi12-adapter-esp --features esp32s3,async,evidence
```

Passed:

```text
. ~/export-esp.sh &&
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build \
  -Z build-std=core --release --target xtensa-esp32s3-none-elf \
  -p sdi12-firmware-esp32-s3 \
  --bin sensor-rmt-rx --bin sensor-rmt-rx-async \
  --bin recorder-rmt-rx --bin recorder-rmt-rx-async \
  --bin recorder-rmt-uart-rx --bin rmt-response-probe \
  --bin rmt-ident-response-probe --bin rmt-binary-response-probe \
  --bin rmt-rx-ascii-response-probe --bin rmt-rx-async-ascii-response-probe \
  --bin rmt-rx-bus-probe --bin sensor-rmt-rx-command-probe \
  --bin recorder-rmt-tx --bin sensor-rmt-tx --bin rmt-tx-line-probe
```

Passed after adding the `esp-rtos` async receive proof:

```text
. ~/export-esp.sh &&
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check \
  -Z build-std=core --target xtensa-esp32s3-none-elf \
  -p sdi12-firmware-esp32-s3 --bin rmt-rx-async-ascii-response-probe
```

Passed:

```text
. ~/export-esp.sh &&
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check \
  -Z build-std=core --target xtensa-esp32s3-none-elf \
  -p sdi12-firmware-esp32-s3 --bin recorder-rmt-rx-async
```

Passed after adding the async responder smoke firmware:

```text
. ~/export-esp.sh &&
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check \
  -Z build-std=core --target xtensa-esp32s3-none-elf \
  -p sdi12-firmware-esp32-s3 --bin sensor-rmt-rx-async --bin recorder-rmt-rx-async
```

Passed:

```text
. ~/export-esp.sh &&
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build \
  -Z build-std=core --release --target xtensa-esp32s3-none-elf \
  -p sdi12-firmware-esp32-s3 --bin rmt-rx-async-ascii-response-probe
```

## RMT-RX Probe Evidence

Short ASCII response:

- TX: `rmt-response-probe`
- RX: `rmt-rx-ascii-response-probe`
- Logs:
  - `reviews/hardware-logs/esp-rmt-rx-short-ascii-tx-20260622-1750.log`
  - `reviews/hardware-logs/esp-rmt-rx-short-ascii-rx-20260622-1750.log`
- Result: four complete `0\r\n` captures, each `bytes=3 crlf=true`.

Long ASCII response:

- TX: `rmt-ident-response-probe`
- RX: `rmt-rx-ascii-response-probe`
- Logs:
  - `reviews/hardware-logs/esp-rmt-rx-long-ascii-tx-20260622-1751.log`
  - `reviews/hardware-logs/esp-rmt-rx-long-ascii-rx-20260622-1751.log`
- Result: four complete identification response captures, each
  `bytes=25 crlf=true`.

Binary response:

- TX: `rmt-binary-response-probe`
- RX: `rmt-rx-bus-probe`
- Logs:
  - `reviews/hardware-logs/esp-rmt-rx-binary-tx-20260622-1752.log`
  - `reviews/hardware-logs/esp-rmt-rx-binary-rx-20260622-1752.log`
- Result: four complete binary packets, each `bytes=10 expected=10
  matches=true`.

Recorder command:

- TX: `rmt-tx-line-probe`
- RX: `sensor-rmt-rx-command-probe`
- Logs:
  - `reviews/hardware-logs/esp-rmt-rx-command-tx-20260622-1752.log`
  - `reviews/hardware-logs/esp-rmt-rx-command-rx-20260622-1752.log`
- Result: four command captures with about 12.5 ms break, 12 ms mark, byte
  `?`, byte `!`, then timeout.

Async short ASCII response:

- TX: `rmt-response-probe`
- RX: `rmt-rx-async-ascii-response-probe`
- Runtime: `esp-rtos 0.3.0` with Embassy time/executor integration.
- Logs:
  - `reviews/hardware-logs/esp-rmt-rx-async-ascii-tx-20260622-1814.log`
  - `reviews/hardware-logs/esp-rmt-rx-async-ascii-rx-20260622-1814.log`
- Result: five complete `0\r\n` captures, each `bytes=3 crlf=true`, with idle
  timeouts between periodic transmissions. This proves the async receive half
  wakes and drains RMT threshold/end events without the blocking poll loop.

Async composed RMT/RMT recorder smoke:

- Sensor: `sensor-rmt-rx`
- Recorder: `recorder-rmt-rx-async`
- Runtime: `esp-rtos 0.3.0` with Embassy time/executor integration.
- Logs:
  - `reviews/hardware-logs/esp-rmt-rx-async-recorder-sensor-20260622-1821.log`
  - `reviews/hardware-logs/esp-rmt-rx-async-recorder-20260622-1821.log`
- Result: at least six complete recorder smoke rounds passed before monitor
  timeout, each with `attempted=9 succeeded=9 skipped=0`.
- Coverage: address query, acknowledge active, identify, measurement, CRC
  measurement, continuous data, metadata, high-volume ASCII, and high-volume
  binary frame switching over `AsyncEspRmtTxBus<AsyncEspRmtRxBus<...>>`.

Async composed RMT/RMT responder + recorder smoke:

- Sensor: `sensor-rmt-rx-async`
- Recorder: `recorder-rmt-rx-async`
- Runtime: `esp-rtos 0.3.0` with Embassy time/executor integration on both
  boards.
- First async/async run exposed intermittent `RetryExhausted { attempts: 9,
  last: ResponseStartTimeout }` failures around short no-break follow-up
  responses. Recorder debug snapshots showed the RMT RX stream armed but seeing
  zero pulse codes, so the failure was treated as a critical turnaround/schedule
  margin issue rather than a decoder error.
- Fix under test: `AsyncEspRmtTxBus` now drives the HAL TX future to completion
  with a tight poll loop before arming the receive half. RMT still owns the
  waveform generation, but the SDI-12 task does not yield across the
  transmit-complete to receive-arm boundary.
- Mixed-pair isolation:
  - `sensor-rmt-rx-async` + `recorder-rmt-rx` passed six full smoke rounds.
  - `sensor-rmt-rx` + `recorder-rmt-rx-async` passed six full smoke rounds.
- Final async/async evidence:
  - A two-minute run passed seven consecutive full smoke rounds.
  - A five-minute run passed sixteen consecutive full smoke rounds.
  - Every recorder round reported `attempted=9 succeeded=9 skipped=0`.
  - Sensor counters confirmed that no-break data, metadata, high-volume ASCII,
    and high-volume binary subcommands were served inside the responder awake
    window rather than merely logging the outer fresh-break command.
- Coverage: address query, acknowledge active, identify, measurement, CRC
  measurement, continuous data, metadata, high-volume ASCII, high-volume binary,
  no-break follow-up commands, ASCII 7E1 to binary 8N1 frame switching, and
  async responder/recorder bus composition.

## Full RMT/RMT Protocol Smoke

- Sensor: `sensor-rmt-rx`
- Recorder: `recorder-rmt-rx`
- Logs:
  - `reviews/hardware-logs/esp-rmt-rx-sensor-20260622-1745.log`
  - `reviews/hardware-logs/esp-rmt-rx-recorder-20260622-1745.log`
- Result: nine complete recorder smoke rounds passed with
  `attempted=9 succeeded=9 skipped=0`.
- Coverage: address query, acknowledge active, identify, measurement, CRC
  measurement, continuous data, metadata, high-volume ASCII, and high-volume
  binary frame switching.
- Note: the sensor log contained one recoverable `FramingError` trace while the
  recorder smoke still passed. Follow-up traces now print RMT debug stats if it
  recurs.

## Baseline Regression Evidence

RMT-TX/GPIO-RX:

- Sensor: `sensor-rmt-tx`
- Recorder: `recorder-rmt-tx`
- Logs:
  - `reviews/hardware-logs/esp-baseline-rmt-tx-gpio-rx-sensor-20260622-1753.log`
  - `reviews/hardware-logs/esp-baseline-rmt-tx-gpio-rx-recorder-20260622-1753.log`
- Result: six complete recorder smoke rounds passed with
  `attempted=9 succeeded=9 skipped=0`.

RMT-TX/UART-RX:

- Sensor: `sensor-rmt-tx`
- Recorder: `recorder-rmt-uart-rx`
- Logs:
  - `reviews/hardware-logs/esp-baseline-rmt-tx-uart-rx-sensor-20260622-1755.log`
  - `reviews/hardware-logs/esp-baseline-rmt-tx-uart-rx-recorder-20260622-1755.log`
- Result: six complete recorder smoke rounds passed with
  `attempted=9 succeeded=9 skipped=0`.

## Current Decision

The ESP32-S3 streaming RMT-RX path is now strong enough to continue promotion
work locally:

- final bytes are preserved in repeated short ASCII, long ASCII, command, and
  binary probes;
- the async RMT-RX receive half captures repeated short ASCII responses on
  owned ESP32-S3 hardware;
- the async composed RMT-TX/RMT-RX recorder path passes repeated full protocol
  smoke rounds on owned ESP32-S3 hardware;
- the async composed RMT-TX/RMT-RX responder and recorder path passes repeated
  full protocol smoke rounds on owned ESP32-S3 hardware;
- full RMT/RMT recorder/sensor protocol smoke passed repeatedly;
- existing RMT-TX/GPIO-RX and RMT-TX/UART-RX paths still pass.

This completes the local owned-board RMT-RX protocol viability target and adds
host coverage for the final-byte accounting bug class. Remaining work before an
upstream or broadly portable ESP claim:

- keep the runnable host tests around hardware-offset windows, wraparound, and
  terminal end-marker discovery in the local HAL reader math;
- review threshold/end/error interrupt status and debug-snapshot behavior at the
  HAL boundary. Those paths are register-backed and were covered here by
  ESP32-S3 target builds plus owned-board smoke rather than a fake host register
  model;
- update public docs and capability matrices to describe the local `esp-hal`
  patch, chip-specific ESP32-S3 assumptions, and upstreamable API shape;
- run review after the implementation/docs are organized into coherent commits.
