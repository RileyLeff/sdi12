# Changelog

All notable changes to this workspace will be documented in this file.

## Unreleased

- Added core SDI-12 command/response parsing, CRC handling, metadata support,
  high-volume ASCII helpers, high-volume binary packet support, and spec-vector
  tests.
- Added hardware-agnostic bus traits, fake-time bus support, blocking,
  polling, and opt-in async bus trait surfaces.
- Added recorder/logger workflows, Appendix B retry behavior, measurement
  sessions, ASCII and binary collection, metadata polling, transparent mode,
  and opt-in async recorder workflows.
- Added sensor/responder framework, retained-data hooks, service-request
  helpers, blocking and opt-in async responder runtimes, metadata and extended
  command support, and high-volume response helpers.
- Added opt-in generic adapter crates for bit-banged transmit, packed UART,
  embedded-io byte streams, and host serialport use.
- Added compliance, hardware-validation, and handler-contract documentation.
