# Raspberry Pi Pico Family

Boards:

- Raspberry Pi Pico
- Raspberry Pi Pico W
- Raspberry Pi Pico 2
- Raspberry Pi Pico 2 W

Roles:

- Recorder/logger.
- Sensor/responder.

Adapter crate:

- `sdi12-adapter-embassy-rp`
- Enable `pio-programs` for compile-time assembled PIO TX/RX, line-control,
  and break/idle run-detection building blocks.

Compile-checked bring-up example:

- `cargo run -p sdi12-adapter-embassy-rp --example rp_bringup`

Flashable firmware package:

- `firmware/rp-pico` owns the Pico-family linker scripts, memory maps, and
  board binaries.
- `waveform` emits the pre-sensor oscilloscope diagnostic.
- `recorder` runs the shared recorder smoke sequence over the RP PIO bus.
- `sensor` runs the demo SDI-12 responder over the RP PIO bus.
- `recorder-gpio` runs the shared recorder smoke sequence over the generic
  semantic GPIO bus.
- `sensor-gpio` runs the demo SDI-12 responder over the generic semantic GPIO
  bus.
- Default builds target Pico/Pico W (`rp2040`, `thumbv6m-none-eabi`).
- Pico 2 / 2 W builds use `--target thumbv8m.main-none-eabihf
  --no-default-features --features rp235x`.
- Add `usb-supervision` to `recorder` or `sensor` when that board should expose
  an Embassy USB CDC serial log to the host. This is a bench supervision
  channel only; it does not carry SDI-12 traffic, and the firmware waits for
  the host to open the CDC interface before starting the smoke run or
  demo-sensor loop. The USB identity is bench-only, not a product VID/PID.

Facade features:

- `embassy-rp-pio`
- `embassy-rp2040` for target checks or firmware using the real Embassy RP2040
  PIO HAL bridge.
- `embassy-rp235x` for target checks or firmware using the real Embassy RP235x
  PIO HAL bridge.
- Select exactly one of `embassy-rp2040` or `embassy-rp235x` for ARM target
  builds.
- `recorder` for logger firmware.
- `sensor` for responder firmware.
- `async` when using Embassy tasks.

Target triples:

- Pico and Pico W: `thumbv6m-none-eabi`.
- Pico 2 and Pico 2 W: `thumbv8m.main-none-eabihf`.

Board-binary build shape:

```sh
cd firmware/rp-pico
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin waveform
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin recorder
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin sensor
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin recorder-gpio
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin sensor-gpio
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x --bin waveform
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x --bin recorder
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x --bin sensor
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x --bin recorder-gpio
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x --bin sensor-gpio
```

USB CDC supervised recorder/sensor builds:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin recorder --features usb-supervision
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin sensor --features usb-supervision
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin recorder-gpio --features usb-supervision
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --bin sensor-gpio --features usb-supervision
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x,usb-supervision --bin recorder
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x,usb-supervision --bin sensor
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x,usb-supervision --bin recorder-gpio
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --target thumbv8m.main-none-eabihf --no-default-features --features rp235x,usb-supervision --bin sensor-gpio
```

Facade target checks that compile today:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv6m-none-eabi --no-default-features --features bringup,recorder,sensor,async,embassy-rp2040
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv8m.main-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-rp235x
```

The explicit `RUSTC=...` form avoids accidentally mixing rustup-installed
embedded targets with a non-rustup `rustc` earlier on `PATH`.

Pinout:

- Choose one data GPIO connected through an external SDI-12 line interface.
- Start with PIO0 unless the application already reserves it.
- Configure both the PIO input-pin base used by `wait ... pin 0` and the
  `jmp pin` selector to the SDI-12 data GPIO when using run detectors.
- Keep the SDI-12 data conductor, ground, and 12 V sensor power documented in
  the firmware README for the specific harness.

Circuit boundary:

- Do not connect a Pico GPIO directly to a field SDI-12 bus.
- The interface circuit must handle negative logic, line release, current
  limiting, source/release resistance, slew-rate limits, and transient
  protection.

Validation steps:

- Bind `sdi12_adapter_embassy_rp::pio_programs` to the selected Embassy RP PIO
  state machine.
- Use `PioProgramAllocation::recorder_smoke`,
  `PioProgramAllocation::responder_detector`, and
  `PioProgramAllocation::responder_full` before assigning state machines. The
  recorder-smoke and detector subsets fit in one PIO block; the legacy full
  responder subset with diagnostic abort IRQs does not.
- Use `PioProgramAllocation::responder_full_compact` for the first one-PIO
  responder bring-up. It fits TX, RX with stop-bit capture, line control,
  compact spacing-run detection, and compact marking-run detection in one PIO
  block by omitting detector abort IRQs.
- Use `PioTimingPlan::new(system_clock_hz)` for the initial 1200-baud clock
  divider, recorder-break loop count, break-detector loop count, and
  marking-idle detector loop count before translating those values into Embassy
  RP HAL register types.
- With `embassy-rp2040` or `embassy-rp235x`, use
  `pio_programs::embassy::{tx_serial_config, rx_serial_with_stop_config,
  line_control_config, run_detector_config}` to produce target-checked
  `embassy_rp::pio::Config` values from loaded programs, a PIO data pin, and
  the timing plan.
- For the first recorder firmware, load recorder programs with
  `pio_programs::embassy::load_recorder_programs` and wrap the selected TX, RX,
  line-control state machines, PIO pin, IRQ flags, and release IRQ in
  `pio_programs::embassy::AsyncRpPioRecorderBus`.
- For the first sensor firmware, load compact responder programs with
  `pio_programs::embassy::load_compact_responder_programs` and wrap the
  selected TX, RX, line-control, shared detector state machines, PIO pin, IRQ
  flags, and event IRQ in `pio_programs::embassy::AsyncRpPioResponderBus`.
- The `waveform` example emits a repeated break, mark, diagnostic ASCII
  7E1 pattern, release, break, mark, diagnostic binary 8N1 pattern, and
  release. Use waveform firmware before attaching a real sensor.
- The `recorder` example selects PIO0, GP16, SM0 for TX, SM1 for RX
  with stop-bit capture, SM2 for line control, and PIO0 IRQ0 for the
  line-control completion IRQ. It logs the command sequence and each smoke step
  over RTT/`defmt`. With `usb-supervision`, it also binds
  `USBCTRL_IRQ`, enumerates as a USB CDC serial device named
  `SDI-12 Pico recorder`, waits for a host connection, and writes line-oriented
  smoke events over that host serial port.
- The `sensor` example selects PIO0, GP16, SM0 for TX, SM1 for RX with
  stop-bit capture, SM2 for line control, SM3 as the shared compact detector,
  and PIO0 IRQ0 for line-control/detector notification. It logs the demo sensor
  command sequence and serve outcomes over RTT/`defmt`. With
  `usb-supervision`, it also exposes the same USB CDC supervision path
  and mirrors serve outcomes and response actions to the host.
- The `recorder-gpio` and `sensor-gpio` examples use the same GP16 data pin and
  Embassy time, but route SDI-12 traffic through the shared semantic GPIO bus
  instead of RP PIO. These examples are the generic-path proof for hardware that
  has usable GPIO direction control and a precise enough timer.
- Use `line_control_program` plus `line_control_loop_count` for the first
  measured recorder break-to-marking path, and measure explicit `release_line`
  timing after the command or response frame.
- Use `rx_serial_program` for data/parity-only capture or
  `rx_serial_with_stop_program` plus the frame decode helpers when the board
  binding needs stop-bit framing-error classification. Measure the stop-bit
  sample margin on hardware before claiming validation.
- Use `spacing_run_detector_program`, `marking_run_detector_program`, and
  `line_run_detector_loop_count` for the first measured responder break and
  post-break marking-idle detection path.
- Use `compact_spacing_run_detector_program` and
  `compact_marking_run_detector_program` when the responder also needs TX and
  timed line-control in the same PIO block.
- Allocate PIO instruction memory per bring-up subset. The current
  recorder-oriented, detector-oriented, and compact full-responder subsets fit
  in one PIO block. The legacy diagnostic full-responder subset does not.
- Plan full responder allocation explicitly: a responder needs RX, TX,
  break/idle detectors, and a release strategy. The compact one-PIO path is the
  first source-ready route. Its current bus binding reconfigures one detector
  state machine between break and marking-idle detection and reports the
  configured threshold as the detected duration until hardware timestamping is
  added. Do not copy those threshold-return values into detected break/idle HIL
  evidence; actual margins must be validated on hardware.
- Treat `RUN_ABORTED_IRQ` as a diagnostic signal during bring-up; avoid routing
  it as an unfiltered CPU interrupt during normal data traffic.
- Arm run-detector state machines while the line is in the opposite state when
  transition-relative timing matters.
- Run `sdi12-bringup`'s ignored recorder HIL entrypoint shape with the real PIO
  bus and record the result as `BringupEvidence`.
- Capture recorder break duration and release timing.
- Capture 1200-baud ASCII 7E1 bit timing.
- Capture high-volume binary 8N1 timing.
- Validate responder break detection, idle detection, response mark, first-byte
  latency, and release timing.
- Exercise `?!`, `a!`, `aI!`, `aM!`, `aD0!`, CRC, and high-volume commands
  first between owned Pico-family recorder and sensor boards. Use a
  commercial logger or field sensor only after the owned path is stable and
  measured.

Current bench result:

- On June 10, 2026, a logic-level owned-board harness passed the full recorder
  smoke repeatedly with `recorder` on RP235x talking to `sensor-gpio` on RP2040.
- The same harness passed repeatedly with `recorder-gpio` on RP235x talking to
  `sensor-gpio` on RP2040.
- The harness used GP16 on each board through 1 kOhm series resistance to a
  shared data node, a 4.7 kOhm pulldown from the node to common ground, and USB
  CDC supervision for host logs. This proves owned-board protocol exchange, not
  12 V SDI-12 electrical compliance.
- Before treating the RP table as final, rerun the latest PIO `sensor` firmware
  with both recorder binaries and attach scope or logic-analyzer captures for
  timing, release, voltage, resistance, and slew-rate evidence.
