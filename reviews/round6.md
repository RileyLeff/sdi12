# Round 6 Parallel Review

Date: 2026-06-06

Source: review workflow run against repository HEAD `0fd1fff` with full SDI-12
v1.4 spec text from `spec.pdf`, `implementation_plan.md`, current code/docs
snapshot from `dirgrab`, `SPEC_COMPLIANCE.md`, and round 5 review/resolution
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
Gemini reported clean. Claude reported clean-for-hardware with minor
API/maintainability findings. Codex found two major software/spec issues and
one minor retry issue.

Resolution: fixed in `bcec96a` (`Fix round 6 protocol review findings`).

- Sensor measurement status responses now validate/build before pending transfer
  state is committed, with sync and async regression tests.
- Sensor and recorder semantic layers now reject zero-count base `M!` and `C!`
  statuses while preserving zero-count unsupported indexed/additional and
  high-volume paths.
- Recorder high-volume binary packet reads retry wrong-address packets in both
  blocking and async modes.
- Removed always-false public request `aborted` fields, simplified
  `MeasurementPlan::unavailable()`, and replaced retained-value buffer magic
  numbers with a named constant.
- Post-fix validation passed:
  `env -u RUSTC_WRAPPER cargo test --workspace --all-features`,
  `env -u RUSTC_WRAPPER cargo check --workspace --no-default-features`, and
  `env -u RUSTC_WRAPPER cargo clippy --workspace --all-targets --all-features -- -D warnings`.

## Major

### 1. Sensor pending state is committed before status response validation

Source: Codex-only.

`Responder::respond_measurement_plan` and the async counterpart install
`pending` before `write_measurement_status_response` validates and encodes the
status response. A handler returning an invalid plan can make `handle_command`
return an error while leaving a pending transfer behind.

Smallest repro: a base `M` handler returns `MeasurementPlan { seconds: 0,
count: 10 }`. The status response cannot be encoded for the one-digit count
field, but `pending` has already been set and a later `D0` can observe stale
state from the failed command.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `Responder::respond_measurement_plan`
- `AsyncResponder::respond_measurement_plan`

Likely fix direction:

- Validate/build the status response first.
- Commit pending transfer state only after encoding succeeds.
- Add blocking and async tests proving failed status encoding does not install
  a pending transfer.

### 2. Measurement status count validation is not command-context aware

Source: Codex-only.

Core status parser/writer validation is width-based only. That correctly allows
zero counts for unsupported additional/indexed measurements and unsupported
high-volume commands, but it also allows base `M` and base `C` to advertise zero
values even though those base commands are support declarations in the spec.

Evidence:

- `crates/sdi12-core/src/lib.rs`
- `write_measurement_status_response`
- `parse_measurement_status_response`
- responder and recorder semantic layers that call width-based validation

Likely fix direction:

- Keep core width-based helpers context-free.
- Add recorder/responder semantic validation for measurement status plans and
  parsed statuses based on `MeasurementKind`.
- Allow zero for additional/indexed unsupported forms and high-volume
  unsupported forms.
- Reject zero for base `M` and base `C` in sensor responses and recorder
  parsed statuses.

## Minor

### 1. High-volume binary packet reads do not retry wrong-address packets

Source: Codex-only.

Blocking and async `read_binary_packet` call `expect_address` outside the retry
acceptance predicate after parsing the packet. A wrong-address packet is an
invalid response under the retry rules, but this path returns
`UnexpectedAddress` immediately rather than retrying like ASCII responses do.

Evidence:

- `crates/sdi12-recorder/src/lib.rs`
- `Recorder::read_binary_packet`
- `AsyncRecorder::read_binary_packet`

### 2. `DataRequest::aborted` and `BinaryDataRequest::aborted` are structurally always false

Source: Claude-only.

Handlers are skipped on aborted paths, so requests that reach handlers always
carry `aborted: false`. The public fields and mock branch are misleading unless
the responder actually invokes handlers for aborted transfers.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `DataRequest`
- `BinaryDataRequest`
- `respond_ascii_data`
- `respond_binary_data`

### 3. `MeasurementPlan::unavailable(width)` ignores its only argument

Source: Claude-only.

The count width is derived from `MeasurementKind::count_width()` at response
encoding sites; `MeasurementPlan::unavailable(width)` discards the parameter.
The signature suggests the width affects the returned plan when it does not.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `MeasurementPlan::unavailable`

### 4. Magic-number `40` retained-value buffers

Source: Claude-only.

`respond_ascii_data` and `respond_continuous` allocate `Vec<AsciiValue, 40>`
directly while the public retained fragmentation default is named
`DEFAULT_RETAINED_ASCII_VALUES = 40`.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `Responder::respond_ascii_data`
- `Responder::respond_continuous`
- async counterparts

## Notes

- Gemini judged the round clean and the implementation ready for real hardware
  validation.
- Claude verified the round 5 binary-count and service-request deadline fixes.
- Claude noted the recorder gives up listening for service requests roughly
  three byte-times before `ttt`; the following break/mark/command overhead means
  `D0` still reaches the sensor after `ttt`. This was treated as an observation,
  not a blocker.
- Claude noted the untimed `service_request()` helper is documented as caller-
  deadline-managed; timed helpers are the safe path.
- Claude noted blocking/async duplication remains the main maintainability
  liability but is an intentional ecosystem tradeoff.
