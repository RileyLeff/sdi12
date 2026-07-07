# SDI-12 Adapter Capability Matrix

This matrix describes what each adapter can honestly provide. It is intentionally
conservative: a transport is not a complete SDI-12 bus unless it can satisfy the
traits needed by the recorder or responder workflow being used.

Compile-time trait bounds enforce many of these distinctions. The docs call them
out because names like "serial" and "GPIO" can otherwise sound more complete
than they are.

## Capability Legend

- `Byte I/O`: can read and/or write framed bytes.
- `Break gen`: can generate recorder breaks.
- `Break detect`: can observe responder wake breaks.
- `Idle detect`: can observe marking idle runs.
- `Release`: can release or otherwise hand off the line after transmission.
- `Frame switch`: can represent 7E1 ASCII and 8N1 binary modes.
- `Hardware proof`: can only be claimed after measurement on the target circuit.

## Matrix

| Adapter | Primary role | Byte I/O | Break gen | Break detect | Idle detect | Release | Frame switch | Hardware proof boundary |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `sdi12-adapter-embedded-io` | Byte-stream transport | yes | no | no | no | no | byte-stream only | Must be composed with line-control, timing, and timeout capabilities before use as SDI-12. |
| `sdi12-adapter-packed-uart` | 7E1-over-8N1 wrapper | delegates | delegates | delegates | delegates | delegates | yes | Inner bus must provide real SDI-12 line and timing behavior. |
| `sdi12-bitbang` | Generic software GPIO PHY | yes | yes | yes | yes | backend-defined | yes | Full logical behavior is fake-time tested, including one-pin and DATA+DIR wire-model equivalence. Electrical timing and true high-Z release depend on the supplied `SemanticLine`, `Timer`, and interface circuit. The optional `embedded-hal` helper is TX-only and drive-marking release only. One-pin and DATA+DIR lines do not observe bus contention while transmitting; a future split-sense TX/RX/OE backend can. |
| `sdi12-adapter-linux-gpio` | Linux `gpiocdev` backend | via generic GPIO | via generic GPIO | via generic GPIO | via generic GPIO | input or drive-marking | via generic GPIO | Linux userspace bit-bang scheduling is not expected to prove 1200-baud bit-period compliance without measurement; line release and electrical behavior must be measured on the target SBC/interface circuit. |
| `sdi12-adapter-rppal` | Raspberry Pi GPIO backend | via generic GPIO | via generic GPIO | via generic GPIO | via generic GPIO | input or drive-marking | via generic GPIO | Raspberry Pi Linux userspace bit-bang scheduling is not expected to prove 1200-baud bit-period compliance without measurement; line release and electrical behavior must be measured on the target board/interface circuit. |
| `sdi12-adapter-embassy-rp` | RP2040/RP2350 PIO bring-up | PIO TX plus RX data/parity/stop capture through target-checked Embassy RP recorder/responder buses | timed PIO spacing-drive-to-marking program through recorder bus | compact PIO spacing-run detector through responder bus | compact PIO marking-run detector through responder bus | explicit input release after command/response, circuit pending | PIO 7E1/8N1 helpers with source-ready stop-bit classification | PIO programs compile, data/frame helpers are tested, and RP2040/RP235x waveform/recorder/sensor firmware examples target-check. A June 10, 2026 Pico-to-Pico logic-level bench passed the full recorder smoke with PIO recorder -> GPIO sensor and GPIO recorder -> GPIO sensor, including high-volume binary frame switching. Final PIO-sensor cross-checks, scope timing, line release, and SDI-12 electrical behavior still need measured evidence before a field-bus compliance claim. |
| `sdi12-adapter-embassy-stm32` | STM32 UART/GPIO/timer bring-up | Generic Embassy STM32 GPIO bitbang bus target-checks for NUCLEO-H7S3L8 recorder/sensor examples; GPIO-TX/USART-RX composition target-checks for NUCLEO-H7S3L8 recorder/sensor/probe bins | via generic GPIO bitbang | via generic GPIO bitbang | via generic GPIO bitbang | input release or drive-marking through `Flex` | target-checked USART 1200-baud 7E1 ASCII and 8N1 binary RX config; GPIO bitbang uses software TX framing; composed bus drains local GPIO echo from the USART RX tap before receive windows | The opt-in `embassy-stm32-gpio` feature adapts `embassy_stm32::gpio::Flex` plus `embassy_time` to the semantic GPIO bus. The opt-in `embassy-stm32-usart` feature exposes config helpers and a blocking USART RX tap bus. The NUCLEO-H7S3L8 GPIO recorder/demo-sensor bins target-build on PB14. The GPIO-TX/USART-RX recorder, demo-sensor, and window-probe bins target-build on PB14 line control plus PA10 USART1_RX tap. Bit timing, scheduler jitter, pin mux, polarity, release impedance, responder latency, and electrical behavior must still be measured on the target STM32 board/interface circuit. |
| `sdi12-adapter-esp` | ESP GPIO/UART/RMT bring-up | Generic `esp-hal` GPIO bitbang bus passed owned-board ESP32-S3 recorder/sensor smoke on GPIO4; RMT-TX/GPIO-RX hybrid passed owned-board smoke on GPIO4 TX plus GPIO5 RX tap; RMT-TX/UART-RX recorder passed owned-board smoke; streaming RMT-TX/RMT-RX recorder and sensor paths passed owned-board blocking and async full protocol smoke | via generic GPIO bitbang or RMT-TX pulse accumulation | via generic GPIO bitbang or streaming RMT RX | via generic GPIO bitbang or streaming RMT RX | input release or drive-marking through `Flex`; RMT-TX open-drain high/marking idle on the rev B harness | target-checked 1200-baud 7E1 ASCII and 8N1 binary UART config; GPIO bitbang uses software framing; RMT-TX/RMT-RX encode and decode 7E1/8N1 through 1 MHz pulse codes and the shared edge decoder | The opt-in `esp-hal-gpio` feature adapts `esp_hal::gpio::Flex` plus `esp_hal::Delay` to the semantic GPIO bus. On June 10, 2026, two ESP32-S3-WROOM-1 boards completed the full recorder smoke over GPIO4 with active-high spacing, input release, 1 kOhm series resistors on each GPIO, a shared 4.7 kOhm pulldown, and common ground. The same day, `recorder-rmt-tx` and `sensor-rmt-tx` completed ten consecutive full smoke rounds on the rev B pull-up/open-drain harness using GPIO4 through 1 kOhm to the shared node, GPIO5 as a receive tap, a shared 4.7 kOhm pull-up, and common ground. On June 20, 2026, `recorder-rmt-tx` and `recorder-rmt-uart-rx` were reconfirmed on the same two-board harness with multiple full smoke passes, including high-volume ASCII and binary frame switching. On June 22, 2026, a repo-local streaming `esp-hal` RMT RX patch preserved final bytes in short ASCII, long ASCII, command, and binary probes; `recorder-rmt-rx`/`sensor-rmt-rx` passed repeated blocking full smoke; `recorder-rmt-rx-async` passed repeated full smoke against both blocking and async sensors; and `sensor-rmt-rx-async` plus `recorder-rmt-rx-async` passed a five-minute, sixteen-round full async smoke with no failures. RMT and UART RX are currently behind `esp-hal/unstable`, and the streaming RMT RX implementation depends on a local HAL patch that still needs upstream-quality review. Protocol timing and release evidence should still be captured on the target ESP32-S3 harness before field-compliance claims. Downstream voltage, power, protection, and field-interface-circuit design are outside this Rust protocol adapter milestone. |
| `sdi12-adapter-serialport` | Host recorder through SDI-12 serial interface | yes | host break request | no generic support | no generic support | adapter/driver-defined | yes | Requires an external SDI-12 serial interface that proves break, release, negative logic, and electrical behavior. |

## Practical Rules

- A recorder path needs `SetFrameMode`, `DriveLine`, `ReleaseLine`, `SendBreak`,
  `Delay`, `WriteByte`, `ReadByte`, and `Flush`.
- A responder path additionally needs `WaitForEvent`, `DetectBreak`, and
  `DetectIdle`.
- A plain UART, USB serial dongle, or `embedded-io` stream is not a complete
  SDI-12 transport by itself.
- A GPIO adapter is only as real as its release behavior, sampling jitter, timer
  precision, and external line interface.
- Protocol adapter validation should measure break duration, bit periods,
  response timing, and line release. Voltage, power, protection, and
  field-interface-circuit design belong to downstream hardware integration
  docs, not the core adapter completion claim.
