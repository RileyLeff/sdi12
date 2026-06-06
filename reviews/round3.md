# Round 3 Parallel Review

Date: 2026-06-06

Source: review workflow run against repository HEAD `9ece9ed` with full SDI-12
v1.4 spec text extracted from `spec.pdf`, full code/docs snapshot from
`dirgrab`, `implementation_plan.md`, and `SPEC_COMPLIANCE.md`.

Models:

- Codex/GPT 5.5 via `codex -a never exec`
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Validation before the round:

- `cargo test --workspace --all-features`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`

Result: validation passed before review. Review result is **not clean**.
Gemini reported clean; Codex and Claude found actionable issues. Claude's first
CLI attempt failed because the local review skill previously passed a financial
budget cap, but the retry completed successfully. The skill has since been
updated and republished as `riley-skills` 1.5.3 with financial caps removed.

Fix status: resolved in `a3a0ac9` and revalidated with:

- `env -u RUSTC_WRAPPER cargo test --workspace --all-features`
- `env -u RUSTC_WRAPPER cargo check --workspace --no-default-features`
- `env -u RUSTC_WRAPPER cargo clippy --workspace --all-targets --all-features -- -D warnings`

## Major

### 1. Binary packets do not validate payload length against declared data type

Source: Codex-only.
Fixed in `a3a0ac9`.

`parse_binary_packet` validates CRC, packet-size consistency, payload length
limit, and the empty invalid-request shape, but it does not reject payload sizes
that are not divisible by `BinaryDataType::value_size()`. That means
`Recorder::read_binary_packet` can accept a malformed packet as a successful
transaction; later `collect_binary_from_session` fails during `decode_values`
without retrying the invalid wire response. The same invariant is missing from
`write_binary_packet`, so a sensor handler can emit an invalid high-volume
binary packet.

Evidence:

- `crates/sdi12-core/src/lib.rs:1538`
- `crates/sdi12-core/src/lib.rs:1709`
- `crates/sdi12-recorder/src/lib.rs:826`
- `crates/sdi12-recorder/src/lib.rs:923`
- `crates/sdi12-sensor/src/lib.rs:1206`

Likely fix direction:

- Reject non-empty binary packet payloads whose length is not an exact multiple
  of the declared data type width.
- Apply the same invariant in the binary packet writer.
- Add parser/writer tests and a recorder retry regression where the first
  binary packet has a valid CRC but a misaligned payload length.

## Minor

### 1. Recorder high-level APIs accept invalid command-family workflows

Source: Codex and Claude.
Fixed in `a3a0ac9`.

`Recorder::start_measurement` accepts `MeasurementKind::Continuous`, sends an
`R` command, then tries to parse a measurement-status response even though
continuous commands return D-style data. `collect_ascii` and
`collect_ascii_from_session` accept `MeasurementKind::HighVolumeBinary`, which
causes ASCII `D` commands to be sent for an `HB` session instead of rejecting the
misuse. `collect_binary_from_session` already rejects non-binary sessions.

Evidence:

- `crates/sdi12-recorder/src/lib.rs:440`
- `crates/sdi12-recorder/src/lib.rs:740`
- `crates/sdi12-recorder/src/lib.rs:773`
- Async counterparts in `AsyncRecorder`

Likely fix direction:

- Reject continuous kinds in measurement-status workflows.
- Reject high-volume binary in ASCII collection workflows before issuing `D`
  commands, and mirror the guard in async APIs.
- Add blocking and async tests that invalid calls return
  `Protocol(InvalidCommand)` without emitting an invalid transaction when
  possible.

### 2. Polling/nonblocking support is still a trait surface, not a workflow

Source: Codex-only.
Resolved as an explicit compliance/plan posture in `a3a0ac9`: polling traits
are documented as a low-level adapter-facing surface, not completed high-level
workflow parity.

`PollingBus` and `PollingResponderBus` exist, but the implementation plan still
claims polling/nonblocking execution-model support. There are no recorder or
sensor polling workflow state machines, adapter implementations, examples, or
capability tests using the polling traits.

Evidence:

- `implementation_plan.md:27`
- `implementation_plan.md:280`
- `crates/sdi12-bus/src/lib.rs:212`

Likely fix direction:

- Either implement high-level polling workflows, or explicitly revise the plan
  and compliance posture so polling traits are documented as a low-level surface
  rather than a completed execution model.
- Because the active goal aims at the implementation/design vision rather than
  only strict SDI-12 wire compliance, this should remain an active review item
  until intentionally resolved.

### 3. Responder-managed ASCII fragmentation has an undocumented fixed capacity

Source: Claude-only.
Fixed in `a3a0ac9`.

`Responder::respond_ascii_data` and `AsyncResponder::respond_ascii_data` use
`Vec<AsciiValue, 40>` for the `read_all_ascii_data` convenience path before
fragmenting. Ordinary `M` responses fit, but concurrent measurements can report
up to 99 values and high-volume ASCII can report more. A handler using the
convenience path with more values than the hidden capacity can silently truncate
if it ignores `Vec::push` failures.

Evidence:

- `crates/sdi12-sensor/src/lib.rs`
- `docs/sensor_handler_contract.md`

Likely fix direction:

- Make the retained full-value capacity explicit, preferably by adding const
  generic responder entry points for users that want responder-managed
  fragmentation of larger retained sets.
- Document the default capacity and steer very large retained sets to
  index-based `read_ascii_data`.
- Add a responder-side high-volume ASCII fragmentation test above `D9`.

## Notes

- Gemini reported clean and judged the remaining work suitable for hardware
  validation.
- Claude and Gemini both considered the implementation substantial, not
  scaffolding or reward-hacked tests.
- Claude noted fake-bus successful byte reads do not advance fake time by byte
  duration. This is a test-model fidelity note, not currently a blocking defect.
- Claude noted `MeasurementPlan::unavailable(width)` ignores `width`; this is
  a small API readability note.
- Hardware-only validation remains correctly documented for electrical levels,
  break/idle edge detection, line release timing, bus contention sensing, Linux
  scheduling jitter, and target-specific adapter validation.
