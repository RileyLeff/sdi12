# Round 5 Parallel Review

Date: 2026-06-06

Source: review workflow run against repository HEAD `28c457f` with full SDI-12
v1.4 spec text extracted from `spec.pdf`, full code/docs snapshot from
`dirgrab`, `implementation_plan.md`, `SPEC_COMPLIANCE.md`, and round 4 fix
context.

Models:

- Codex/GPT 5.5 via `codex -a never exec`
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Validation before the round:

- `env -u RUSTC_WRAPPER cargo test --workspace --all-features`
- `env -u RUSTC_WRAPPER cargo check --workspace --no-default-features`
- `env -u RUSTC_WRAPPER cargo clippy --workspace --all-targets --all-features -- -D warnings`

Result: validation passed before review. Review result is **not clean**.
Gemini reported clean. Claude reported clean with notes. Codex found two
software/protocol issues that need fixes.

## Major

### 1. High-volume binary responder output is not checked against advertised count

Source: Codex-only.
Fixed in `fcf8259`.

Round 4 fixed advertised-count enforcement for ASCII `D` responses, but
high-volume binary `DB` responses still bypass the invariant. Binary handlers
receive only the packet index and return raw payload bytes plus a
`BinaryDataInfo`; `respond_binary_data` and the async counterpart write the
packet without validating that the payload decodes to no more values than the
pending `MeasurementPlan.count`.

Smallest repro: an `HB` plan advertises `count = 1`, then `read_binary_data(0)`
writes two `i16` values and returns `BinaryDataType::I16`. The responder emits
a valid binary packet containing two values instead of rejecting the response.
The recorder catches over-count when collecting, but the sensor framework can
still generate a noncompliant packet.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `BinaryDataInfo`
- `SensorHandler::read_binary_data`
- `AsyncSensorHandler::read_binary_data`
- `Responder::respond_binary_data`
- `AsyncResponder::respond_binary_data`

Likely fix direction:

- Add a binary data request type or otherwise pass pending kind/index/count to
  binary handlers.
- Validate binary payload length against the data type width and pending count
  before writing a packet.
- Add blocking and async responder tests where a handler advertises one binary
  value but returns two.

### 2. Service-request deadline checks allow starting before `ttt` but completing after `ttt`

Source: Codex-only.
Fixed in `fcf8259`.

The SDI-12 v1.4 spec says the entire service request must be returned before
`ttt` seconds have elapsed. `service_request_outcome` returns `Ready` for any
`elapsed < processing_time`, and runtime helpers immediately write the service
request. For a one-second measurement, a service request beginning at 999 ms
cannot finish before the one-second deadline because it still needs the
pre-response mark and three 7E1 bytes. Recorder waiting mirrors this looseness:
it waits up to `ttt` for the first service-request byte, then reads CR/LF after
the deadline.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `service_request_outcome`
- `serve_service_request_since`
- `serve_service_request_since_async`
- `crates/sdi12-recorder/src/lib.rs`
- `wait_for_service_request`
- SDI-12 v1.4 section 4.4.6: "The entire service request must be returned
  before ttt seconds ... have elapsed."

Likely fix direction:

- Account for the response mark plus `a<CR><LF>` wire time when deciding whether
  a sensor can still issue a service request before the `ttt` boundary.
- Make recorder service-request waiting use a deadline for the whole
  `a<CR><LF>` line rather than only the first byte.
- Add fake-time tests around boundary cases near `ttt`.

## Notes

- Claude and Gemini judged round 5 clean and ready for hardware testing; both
  verified the round 4 ASCII-count and reserved-extension fixes.
- Claude noted the direct ASCII path enforces per-fragment count but cannot
  prove cumulative count across repeated/out-of-order index-aware `D` reads.
  This is documented in `docs/sensor_handler_contract.md` and remains a handler
  contract issue for index-aware fragmentation.
- Claude noted the polling traits remain unimplemented/unexercised but honestly
  documented as low-level adapter-facing surface only.
- Claude recommended a future in-process recorder/responder loopback test. This
  would be valuable but was not treated as a blocking spec-compliance issue.
- Hardware-only validation remains correctly documented for electrical limits,
  real edge/break/idle timing, OS jitter, line release, contention, and
  target-specific adapters.

## Resolution

Commit `fcf8259` fixed both major findings.

- Added `BinaryDataRequest` so binary handlers receive kind/index/count context,
  and made sync/async responders reject high-volume binary packets that decode
  to more values than advertised.
- Made timed service-request helpers reserve wire time for the entire
  `a<CR><LF>` response, including runtime mark-before-response where applicable,
  and made recorder service-request waits use an absolute deadline for the
  complete response.
- Added blocking and async regression tests for binary over-count responses,
  late service requests, recorder waits, and fake delayed-byte reads.

Validation after the fix:

- `env -u RUSTC_WRAPPER cargo test --workspace --all-features`
- `env -u RUSTC_WRAPPER cargo check --workspace --no-default-features`
- `env -u RUSTC_WRAPPER cargo clippy --workspace --all-targets --all-features -- -D warnings`
