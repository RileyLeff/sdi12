# Round 4 Parallel Review

Date: 2026-06-06

Source: review workflow run against repository HEAD `78e00eb` with full SDI-12
v1.4 spec text extracted from `spec.pdf`, full code/docs snapshot from
`dirgrab`, `implementation_plan.md`, `SPEC_COMPLIANCE.md`, and the round 3 fix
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
Gemini reported clean. Claude reported clean-for-core with one minor and notes.
Codex found one major and one minor. Claude's first CLI attempt was mistakenly
stopped by the orchestrator after a long silent period; a retry completed and is
the Claude result counted here.

Fix status: resolved in `65ce806` and revalidated with:

- `env -u RUSTC_WRAPPER cargo test --workspace --all-features`
- `env -u RUSTC_WRAPPER cargo check --workspace --no-default-features`
- `env -u RUSTC_WRAPPER cargo clippy --workspace --all-targets --all-features -- -D warnings`

## Major

### 1. Sensor responses can exceed the advertised measurement count

Source: Codex-only.
Fixed in `65ce806`.

`Responder::respond_measurement_plan` records the pending transfer kind, CRC,
timing, and service-request state, but not the `MeasurementPlan.count` that was
advertised to the recorder. `respond_ascii_data` and the async counterpart then
emit whatever `read_ascii_data` or `read_all_ascii_data` returns for each `D`
fragment, with no responder-side guard that prevents more ASCII values than the
advertised count from being returned.

This is already visible in the test mock: normal `M` advertises one value, but
`MockSensor::read_ascii_data` returns two values for `D0`; tests parse the
response but only assert the first value. A real device using the responder
framework could therefore produce spec-inconsistent status/data pairs without
the library catching it.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `Responder::respond_measurement_plan`
- `Responder::respond_ascii_data`
- `AsyncResponder::respond_measurement_plan`
- `AsyncResponder::respond_ascii_data`
- `MockSensor::identify_measurement`
- `MockSensor::read_ascii_data`

Likely fix direction:

- Store the advertised count in `PendingTransfer`.
- Enforce the count across ASCII `D` fragments in blocking and async responder
  paths, rejecting excess values before writing a wire response.
- Add tests for handler-returned excess values and responder-managed
  `read_all_ascii_data` excess values.
- Adjust existing mocks/tests so advertised status and emitted data agree.

## Minor

### 1. Manufacturer extended commands beginning with reserved letters are unreachable

Source: Codex and Claude.
Fixed in `65ce806`.

The docs say extended commands need not use `X`, because the spec recommends
but does not require that prefix. However, the sensor runtime calls
`parse_command`, whose strict basic parser returns `InvalidCommand` for unknown
reserved-letter bodies such as `0HFOO!`, `0MEASURE!`, or `0M99!`. Because
`parse_command` does not fall through to the explicit extended parser for
`InvalidCommand`, these commands never reach `SensorHandler::extended_command`.

Single-line extended responses are also currently handler-provided raw strings;
multi-line responses are framed by the responder, while single-line framing is
left to the handler contract.

Evidence:

- `crates/sdi12-core/src/lib.rs`
- `parse_command`
- `is_reserved_command_body`
- `parse_extended_command_parts`
- `crates/sdi12-sensor/src/lib.rs`
- `Responder::handle_command`
- `Responder::serve_command_after_start`
- `docs/extended_commands.md`

Likely fix direction:

- Add an explicit sensor-side fallback or opt-in path that routes invalid
  reserved-letter bodies through `parse_extended_command` when the command is
  addressed to this sensor and the handler supports it; or explicitly document
  that reserved-letter vendor extensions are unsupported by the runtime.
- Prefer a tested implementation path over a docs-only restriction, because the
  project currently positions non-`X` manufacturer commands as supported.
- Clarify and/or enforce single-line extended response framing obligations.

## Notes

- Gemini judged the implementation clean and ready for real hardware testing.
- Claude judged the implementation clean for core logic and ready for real
  hardware testing, but still flagged the reserved-letter extended command gap
  as a minor.
- Claude noted `PollingBus` and `PollingResponderBus` remain unimplemented and
  unexercised. This matches the current documented posture that polling is a
  low-level adapter-facing surface, not high-level workflow parity.
- Claude noted change-address quiet-window handling is delegated to callers.
  This appears documented and is a scheduling-policy tradeoff rather than a
  core blocker.
- Claude noted the metadata 75-character limit is interpreted as including the
  address. This conservative interpretation should be documented if it remains
  intentional.
- Hardware-only validation remains correctly documented for electrical limits,
  line release, response-start timing, contention, Linux scheduling jitter, and
  target-specific Embassy/ESP adapters.
