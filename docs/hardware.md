# SDI-12 Hardware Guide

This workspace keeps SDI-12 protocol logic hardware agnostic, but a compliant
system still depends on the physical interface. This guide records the hardware
assumptions adapters must satisfy and the validation work that cannot be proven
by unit tests alone.

## Bus Conductors

An SDI-12 bus has three conductors:

- Serial data.
- Ground.
- 12 V sensor power.

The specification does not require one connector style. Product examples should
therefore document the pinout they use rather than implying that any connector
is canonical.

## Data Line

The data conductor is bidirectional and must be releasable by every transmitter.
In Rust terms, an adapter that can participate in complete recorder traffic
needs at least `DriveLine`, `ReleaseLine`, `SendBreak`, byte read/write, flush,
delay, and frame-mode control. A sensor/responder adapter also needs break and
idle detection.

SDI-12 uses negative logic:

- Marking is logical 1 and low voltage, specified as -0.5 V to 1.0 V.
- Spacing is logical 0 and high voltage, specified as 3.5 V to 5.5 V.
- The transition region from 1.0 V to 3.5 V is undefined.

Do not connect ordinary MCU GPIO directly to a field SDI-12 bus. The interface
normally needs level shifting, current limiting, inversion or open-drain style
behavior as appropriate for the circuit, and protection suitable for the cable
environment.

## Reference Topologies

These diagrams show the wiring boundaries adapters should document and validate.
They are not certified schematics; choose component values, protection parts,
and power design for the target installation, then measure them against the
electrical limits below.

### USB Or Host Serial Recorder

```text
Linux/macOS/Windows host
  USB or UART
      |
      v
USB/serial SDI-12 interface
  - 1200 baud 7E1 support or packed 8N1 mapping
  - break generation
  - line release / high impedance transmit-off behavior
  - negative-logic SDI-12 electrical layer
      |
      +---- SDI-12 data conductor
      +---- SDI-12 ground
      +---- 12 V sensor supply
```

Use `sdi12-adapter-serialport` only after validating that the external adapter
handles the SDI-12 electrical layer. A plain USB UART is usually not enough by
itself.

### MCU Or SBC GPIO Interface

```text
MCU / Raspberry Pi / Linux GPIO
  GPIO or UART/PIO/RMT pin
      |
      v
SDI-12 line interface
  - inversion or equivalent negative-logic mapping
  - controlled drive for marking and spacing
  - releasable transmit path for bus turnaround
  - source/release resistance network
  - transient and cable protection
      |
      +---- SDI-12 data conductor
      +---- SDI-12 ground
      +---- isolated or shared 12 V sensor supply as designed
```

Recorder mode needs reliable break generation, byte timing, response sampling,
and release. Sensor mode also needs break detection, idle detection, and
bounded first-byte response latency.

### Shared Bus Ground And Power

```text
Recorder/logger ground ---- SDI-12 ground ---- sensor grounds
Recorder/logger data   ---- SDI-12 data   ---- sensor data pins
12 V supply positive   ---- SDI-12 12 V   ---- sensor power inputs
```

Validate ground voltage drop under load, power voltage at the farthest sensor,
and transient protection for the cable environment. Product examples should
include their connector pinout and any grounding/isolation constraints.

## Electrical Limits To Validate

Adapter hardware should be validated against these physical requirements:

- Transmitter-on DC source resistance is greater than 1000 ohms and less than
  2000 ohms.
- Transmitter-off resistance to ground is 160K to 360K ohms.
- Marking and spacing data-line voltages satisfy the negative-logic ranges
  above.
- Data-line slew rate does not exceed 1.5 V/us.
- A loaded 12 V line remains between 9.6 V and 16 V.
- Grounding keeps voltage drop within the installation requirements.
- Transient protection is appropriate for the installation.
- The bus supports the expected cable length and sensor count.

These are circuit and installation properties. Software tests can check that an
adapter calls the right traits in the right order, but an oscilloscope, meter,
load, real cable, and representative sensors are needed to claim electrical
compliance.

## Host Serial Adapters

The `sdi12-adapter-serialport` crate is intended for Linux, desktop, and SBC
recorder applications that reach SDI-12 through a serial or USB interface. It
can configure 1200-baud 7E1 ASCII traffic, switch to 8N1 for binary traffic, set
per-read timeouts, and request host-driver break signaling.

That does not automatically make a generic UART or USB serial dongle an SDI-12
interface. Validate that the external adapter handles the SDI-12 data-line
electrical layer, line release, negative logic, and bus contention behavior.
Responder mode on a non-real-time OS should be considered unvalidated until the
target hardware and driver prove break detection, idle detection, response
latency, and release timing.

## Generic GPIO Adapters

The `sdi12-bus::line` module contains the reusable software-line contracts:
`SemanticLine`, `Timer`, `LevelMapping`, `DirectionPin`, and `DataDirLine`.
The `sdi12-bitbang` crate is the reusable software-timed GPIO bus engine built
on those contracts. It lets Linux GPIO, MCU GPIO/timer code, and target-specific
software-line shims share the same logical SDI-12 bit timing, break/idle
detection, 7E1 packing/unpacking, and 8N1 binary behavior.

`DataDirLine` composes an input-release-capable DATA line with a direction pin
for DATA+DIR interface boards such as `hardware/sdi12-phy`. It validates at
construction time that the inner DATA line really releases high-Z, sequences
turnarounds through marking/idle, and keeps the DIR transition from running on
every bit. This is still a software GPIO PHY: it does not provide transmit-time
contention observation unless the underlying line has a separate sense path.

The generic crate does not prove the physical line. A backend must still prove
that its release operation really releases the bus, that sampling jitter is
within bounds, and that the external circuit handles negative logic, source
resistance, release resistance, voltage levels, slew rate, and protection.

The optional `embedded-hal` helper intentionally implements release by driving
the marking state because portable `embedded-hal` GPIO traits do not expose
direction switching or high impedance. Use it only with circuits where driving
marking is the intended released/idle behavior. For true high-Z release, write a
target-specific `SemanticLine` backend.

## Linux GPIO Adapters

The `sdi12-adapter-linux-gpio` crate is intended for full Linux boards that can
access a GPIO line through the GPIO character device. It provides a `gpiocdev`
backend for `sdi12-bitbang` that can reconfigure the line as output for
marking/spacing and as input for release.

The `sdi12-adapter-rppal` crate provides the Raspberry Pi-specific version of
that backend by adapting `rppal::gpio::IoPin` to the same semantic line trait.

This is a best-effort userspace adapter. Linux userspace bit-banging should not
be assumed to meet 1200-baud bit-period compliance before measurement; scheduler
jitter may make strict data-bit timing fail even when coarse break generation
looks acceptable. Before using it as a recorder, validate break duration, bit
periods, line release, electrical inversion, and response sampling on the target
board. Before using it as a responder, also validate break detection, idle
detection, first-byte latency, and scheduling jitter under the target OS load.

## MCU Adapters

For STM32, ESP32, RP2040/RP2350, and similar MCUs, prefer a small adapter crate
that binds the platform HAL or peripheral to the `sdi12-bus` capability traits.
Good candidates are:

- UART configured as true 7E1 plus a GPIO or peripheral break mechanism.
- UART in raw 8N1 mode wrapped by `sdi12-adapter-packed-uart` when true 7E1 is
  awkward.
- RP PIO, ESP RMT, or timer/GPIO bit-banging where precise break/idle timing is
  needed.

Chip-specific crates should remain opt-in facade features so users of other
targets do not inherit unrelated HAL dependencies.

## Hardware Validation Checklist

For each hardware-facing adapter, record the bench run in
`sdi12-bringup::evidence::BringupEvidence` where possible, then summarize the
result in `docs/platform_validation.md`. The evidence record should include:

- Board, MCU or host, OS if relevant, and exact adapter circuit.
- Exact backend resources, such as PIO block, UART, timer, or RMT channel.
- SDI-12 sensor or recorder used for the test.
- Wiring and bus power arrangement.
- Command sequence used for recorder mode.
- Break/idle/response timing measurements. Detector APIs that report only a
  configured recognition threshold are useful for firmware control flow, but do
  not count as measured HIL timing evidence.
- Frame-mode measurements for 7E1 ASCII and 8N1 binary traffic.
- Data-line marking and spacing voltage levels, source resistance, release
  resistance, and slew rate.
- Known limitations, especially for responder mode.

For recorder smoke runs, prefer checking the record through
`RecorderHilCase::check_evidence`. That keeps the evidence requirements tied to
the exact smoke options and returns one summary for missing fields, timing limit
issues, and electrical limit issues; for example, a full smoke run that includes
high-volume binary also requires a captured 8N1 binary bit period. Firmware can
write the canonical command-sequence text with
`RecorderHilCase::write_command_sequence`, then prefer
`RecorderHilCase::check_evidence_report` plus `write_evidence_report` for
serial logs or host-side bench notes. The report uses `EvidenceField::label()`,
`TimingLimitIssue::label()`, and `ElectricalLimitIssue::label()` as stable
names and includes measured-vs-limit details for timing and electrical issues.
For responder bring-up, use `SensorHilCase::check_evidence` to require detected
break timing, detected idle timing, response mark, first-byte latency, release
timing, and the same electrical measurements. When the responder firmware uses
`BringupDemoSensor`, prefer `SensorHilCase::check_demo_sensor_evidence_report`
and print the command text from `BringupDemoSensor::write_command_sequence` or
`SensorHilCase::write_demo_command_sequence` so the evidence proves the full
demo command suite was exercised.

For baud evidence, capture the actual 1200-baud bit period separately from the
Section 7 +/-0.40 ms protocol-interval tolerance. The bring-up evidence checker
uses a tighter project gate for bit periods because +/-0.40 ms is far too wide
for a single 1200-baud bit.

If a subtask reaches this checklist and cannot proceed without hardware, it is
a valid stopping point for that adapter only. Core protocol, fake-time state
machines, feature gates, and non-hardware tests should continue independently.
