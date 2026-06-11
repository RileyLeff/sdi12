# STM32 Adapter Design

This document captures the first STM32 SDI-12 implementation target. It is
software-only design guidance for the adapter crate and NUCLEO-H7S3L8 firmware;
electrical level shifting and field-power choices live outside the Rust
library.

## V1 Composition

The first STM32 path is a two-pin composition:

- GPIO/timer line-control TX pin for break generation, marking intervals,
  byte transmission, and release.
- USART RX tap pin tied to the same data node for peripheral byte receive.

The GPIO side remains authoritative for SDI-12 line semantics. It can drive
spacing/marking, release to high impedance, sample the line, and measure break
and idle runs. The USART side only replaces byte sampling after a valid command
or response window has started.

This keeps the protocol contract honest:

- TX timing provenance: software timed GPIO/timer.
- RX timing provenance: peripheral byte receive.
- Break and idle detection provenance: software measured GPIO/timer.
- Release provenance: high-impedance GPIO release.
- Echo handling: drain the USART RX tap after local GPIO transmissions before
  waiting for remote bytes.

The same composed bus can support both recorder and sensor roles. Recorders use
GPIO for command TX and USART RX for responses. Sensors use GPIO for break/idle
detection, USART RX for command bytes, and GPIO for responses.

## NUCLEO-H7S3L8 Bring-Up Shape

The NUCLEO-H7S3L8 firmware uses `embassy-stm32` as the first implementation
path:

- `PB14`: line-control GPIO in active-high-spacing mode, connected to the shared
  SDI-12 data node through the bench resistor harness.
- `PA10`: USART1 RX tap connected to the same data node as a high-impedance
  listener.
- `USART1`: 1200 baud, 7E1 for normal SDI-12 ASCII and 8N1 for high-volume
  binary.
- Embassy time/TIM2: blocking timing source for the GPIO adapter.

The firmware should expose:

- a recorder smoke binary using GPIO TX plus USART RX;
- a demo sensor binary using the same composed bus;
- a recorder-side USART window probe that sends a command and logs byte/error
  events in the response window.

## Later STM32 Paths

Single-pin USART half-duplex with GPIO/alternate-function handoff is a later
premium path, not v1. It can reduce pins and use more USART hardware, but it
adds family-specific pin-mux, open-drain/release, turnaround, and handoff
failure modes. It should not replace the two-pin path until bench evidence
shows it preserves break generation, release timing, echo behavior, and sensor
response latency.

Timer input capture plus the shared edge decoder is the preferred next premium
RX path. It can measure break, idle, and byte edges directly rather than relying
on software GPIO polling or byte-only USART status. DMA-backed timer capture is
useful when the target family and memory topology make it reliable.

## Family Notes

STM32 DMA is widespread, including C, G, U, and H families, but the details are
not uniform. Adapter code should stay capability-oriented and keep
family-specific setup in opt-in modules or firmware wrappers.

- C-series and other cost-focused parts may have fewer USARTs, timers, DMA
  streams, and pin alternate-function choices. GPIO bitbang and two-pin
  USART-RX composition are the broadest first targets.
- G-series parts often have strong timer/DMAMUX options and are good candidates
  for timer-capture RX once the edge decoder path is ready.
- U-series parts add low-power and clock-domain concerns. SDI-12 timing should
  be tied to a timer source that remains accurate in the selected power mode.
- H-series parts, including H7, have excellent timers and DMA, but cache and
  memory-domain placement matter for DMA buffers. Timer-capture DMA buffers
  should live in a DMA-visible memory region with explicit cache policy.

## Async Status

The first STM32 adapter is blocking. The crate should not advertise an
STM32-specific async feature until it has real async bus implementations behind
it. The facade crate may still expose project-wide async protocol traits for
other adapter families; that is distinct from claiming an async STM32 backend.
