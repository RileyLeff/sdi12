# Sensor Handler Contract

`sdi12-sensor` separates protocol mechanics from the application code that owns
measurements, calibration, nonvolatile settings, and metadata. The responder can
parse commands, check addresses, encode responses, apply basic abort rules, and
track pending transfers, but a complete sensor still depends on the
`SensorHandler` or `AsyncSensorHandler` implementation honoring these
contracts.

## Blocking And Async Handlers

Use `SensorHandler` with `Responder` when handler callbacks can complete
without awaiting peripheral work. This is a good fit for polling state machines,
pre-buffered measurements, and simple blocking HAL code.

With the `async` feature enabled, use `AsyncSensorHandler` with
`AsyncResponder` when a callback needs to await work such as an Embassy ADC,
I2C, SPI, flash, or synchronization primitive. `Responder::serve_one_async`
remains available for the common "async bus, synchronous handler" case;
`AsyncResponder::serve_one` is the "async bus, async handler" path.

Both handler traits follow the same protocol contract. The async version only
changes when callback work may suspend; it does not change SDI-12 timing,
retained-data, CRC, metadata, or service-request obligations.

## Basic Commands

Basic protocol commands must not alter calibration or measurement state unless
the command explicitly requires a state change.

- `a!` and `?!` acknowledge presence only.
- `aI!` reports identification only.
- `aAb!` changes the software address through `set_address`.
- Metadata queries report metadata only.

If changing the software address requires a nonvolatile write during which the
sensor must not answer commands, return `Some(ADDRESS_CHANGE_QUIET_PERIOD)` or
another device-appropriate duration from `address_change_quiet_period`. The
clock-backed responder runtimes enforce that quiet window after the address
change response has been transmitted.

Do not hide calibration, factory reset, or other stateful behavior behind basic
commands. Put vendor-specific behavior behind explicit extended commands and
document it for the device.

## Measurement Identity

CRC and non-CRC variants of the same measurement command must produce the same
measurement values. The CRC suffix only changes wire integrity checking.

For example, `aM!` and `aMC!` should start equivalent measurements, and later
`aD0!` should return the same values except that the CRC variant is encoded with
CRC. The `DataRequest::crc` flag tells a handler which response encoding is
expected; it is not permission to substitute different data.

`DataRequest::advertised_count` carries the count from the status response for
pending `D` requests. It is `None` for continuous `R` commands because those
commands return data directly without a preceding measurement-status response.
Handlers that fragment data by `index` must keep the total retained data
consistent with the advertised count.

`BinaryDataRequest::advertised_count` carries the same status-response count
for pending high-volume binary `DB` requests. The responder rejects a binary
packet whose payload decodes to more values than advertised for the returned
`BinaryDataType`; handlers still own stable packet indexing and retained
measurement storage.

Likewise, identify-measurement commands should report the same timing and count
as the matching measurement command without starting or replacing the pending
measurement.

## Advertised Version Requirements

`IdentificationParts::compatibility` is a promise made by the sensor
application. Use `Version::requires_crc_support()` and
`Version::requires_metadata_support()` to check the SDI-12 feature thresholds:
version 1.3 and newer sensors must support CRC measurement commands, and version
1.4 and newer sensors must support metadata commands.

The responder can route CRC and metadata commands, but it cannot prove that a
handler's values, parameter catalog, or documented units are semantically
complete for the advertised version.

## Retained Data

The framework keeps the pending transfer kind and abort state, but the handler
owns the actual measurement buffer. To match SDI-12 behavior:

- Retain measured data until a new data-returning command replaces it.
- Return repeated `D` requests from the retained data, not from a fresh
  measurement unless the command started one.
- Return an empty valid data response after an aborted non-concurrent
  measurement.
- Do not return more ASCII values than the status response advertised. The
  responder rejects a single returned fragment or responder-managed retained set
  that is larger than the advertised total.
- Do not return more high-volume binary values than the status response
  advertised. The responder validates the returned binary payload against its
  data type before writing the packet.
- For fragmented data, never split one ASCII value across two `D` responses.

The blocking responder runtime records when an `M`, `MC`, or `V` response has
finished. For `ttt > 0`, a later break aborts the retained non-concurrent
transfer while the required service request is still open, even if
`measurement_ready(kind)` would already return `true`. Once the service request
has been emitted, or a timed runtime reaches the advertised `ttt` boundary and
expires the service-request opportunity, the following `D` command can retrieve
the retained data. Immediate `ttt == 000` measurements preserve data across a
break as soon as the response has completed. The untimed `on_break()` hook has no
elapsed-time boundary, so it treats an open required service request as
abortable.

Handlers can either return one already-fragmented response from
`read_ascii_data`, or opt into responder-managed ASCII fragmentation by
implementing `read_all_ascii_data` and returning the retained full value set.
The responder uses the core fragmentation helper to pick the requested `D`
fragment without splitting a value.

The default direct responder and runtime entry points retain up to
`DEFAULT_RETAINED_ASCII_VALUES` full values for responder-managed
fragmentation. If a device wants the responder to fragment a larger retained
set, such as high-volume ASCII data spanning `D10` or later, call
`handle_command_with_value_capacity` or the async counterpart with a larger
const generic value. Runtime loops and very large data sets should usually
prefer index-aware `read_ascii_data` implementations so the handler can serve
stable fragments without copying the whole retained measurement into the
response stack frame.

High-volume ASCII and binary handlers may still use the `index` in
`DataRequest` or `BinaryDataRequest` to return stable fragments or packets for
large retained measurements.

## Metadata Fields

Metadata responses are CSV-like fields terminated by `;`.

- Field one should be a short parameter identifier. Use a concise ID or SHEF
  code when the measured quantity has one.
- Field two is the unit string and should be present even for unitless values.
- Additional fields may describe precision, method, sensor-specific context, or
  application hints.
- Fields must not contain `,` or `;`.

The core writer and parser enforce delimiter and length rules. They cannot
decide whether a parameter identifier is semantically appropriate for a device.

## Service Requests And Concurrent Work

For non-concurrent measurements with `ttt > 0`, the responder marks that a
service request is required and `service_request()` emits the one-shot
`a<CR><LF>` response after `measurement_ready(kind)` returns `true`. The handler
remains responsible for making data available before advertising readiness.
Until then, `service_request()` returns `None` and can be called again later.

Use `service_request_after_elapsed(elapsed)` when the runtime tracks elapsed
time since the measurement command. It reports pending, ready, expired, or not
required and prevents a service request whose full `a<CR><LF>` response cannot
finish before the advertised `ttt` deadline. The untimed `service_request()`
helper is for runtimes that already enforce the deadline externally.

Blocking runtimes with a monotonic clock can call `serve_service_request_since`
with the captured measurement start time. Async runtimes can call the matching
`serve_service_request_since_async` on `Responder` or
`serve_service_request_since` on `AsyncResponder`. These helpers compute elapsed
time, reserve the mark-before-response plus response byte time, write the
service request only when ready and able to finish before `ttt`, and report
whether it sent, is pending, expired, or was not required.

Concurrent and high-volume measurements must not issue service requests. The
recorder side polls them after their reported processing interval.

## Extended Commands

Extended commands are vendor-defined. Keep them explicit, documented, and
separate from basic SDI-12 behavior. Multi-line extended text should obey the
line length and terminator rules enforced by `sdi12-core`. See
`docs/extended_commands.md` for the recorder transparent-mode and sensor handler
patterns.
