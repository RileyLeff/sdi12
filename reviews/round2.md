# Round 2 Parallel Review

Date: 2026-06-06

Source: review workflow run against repository HEAD `78eb89a` with full SDI-12
v1.4 spec text extracted from `spec.pdf`, full code/docs snapshot from
`dirgrab`, `implementation_plan.md`, and `SPEC_COMPLIANCE.md`.

Models:

- Codex/GPT 5.5 via `codex -a never exec`
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Validation:

- `cargo test --workspace --all-features`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`

Result: validation passed. Review result is **not clean** because Codex found
state-machine findings that were locally spot-checked against the code and spec.
Claude and Gemini did not agree on those major findings, so they should be
treated as high-priority verified questions/fixes rather than settled consensus.

Notes on process:

- `dirgrab` panicked while extracting `spec.pdf`; the review packet excluded the
  binary PDF and included `pdftotext -layout` output instead.
- Prior `reviews/` content was excluded from the model prompt so reviewers did
  not review earlier review notes.
- The shell wrapper used for model calls accidentally assigned to zsh's readonly
  `status` variable after outputs were written. This affected wrapper exit
  codes only; all three model output artifacts were produced.

## Major

### 1. Concurrent/high-volume ready data can be aborted by unrelated same-address commands

Source: Codex-only, locally verified.

`Responder::apply_concurrent_abort_rule` aborts any pending concurrent or
high-volume transfer for a valid same-address command unless the command is a
matching `D`/`DB` request and `measurement_ready` is true. That means an
acknowledge, metadata, or extended command can mark completed concurrent data as
aborted.

The SDI-12 spec says same-address commands abort a concurrent measurement while
the sensor is in the process of that measurement. Once finished, concurrent data
must be retained until another `C`, `M`, `V`, or another command that returns
data via `D0`.

Evidence:

- `crates/sdi12-sensor/src/lib.rs:964`
- `crates/sdi12-sensor/src/lib.rs:1700`

Likely fix direction:

- Only apply the concurrent abort rule while the measurement is still in
  process.
- Preserve ready concurrent/high-volume data across non-data same-address
  commands unless a new measurement/data-returning command supersedes it.
- Add blocking and async tests for ready concurrent/high-volume data followed by
  `a!`, metadata, and an extended command.

### 2. Break before service request may fail to abort ready-but-unannounced `M/MC/V`

Source: Codex-only, locally verified.

`Responder::apply_break_to_pending` preserves non-concurrent data when
`measurement_ready()` is true, even if a required service request has not yet
been issued. The spec's abort rule is keyed to whether the break happens before
the service request, not merely whether the handler could produce data.

Evidence:

- `crates/sdi12-sensor/src/lib.rs:991`
- `docs/sensor_handler_contract.md:88`
- SDI-12 v1.4 section 4.4.5.1

Likely fix direction:

- For non-concurrent `M/MC/V` with `service_request_required` and
  `service_request_closed == false`, a detected break should abort the pending
  transfer even if the handler reports ready.
- Add blocking and async tests for "ready before service request, then break"
  returning address-only data on later `D0`.
- Update `docs/sensor_handler_contract.md` if needed.

### 3. Recorder collectors accept more values than the advertised count

Source: Codex-only, locally verified.

`collect_ascii_from_session` and `collect_binary_from_session` stop collecting
once `values.len() >= status.count`, but they return the entire vector after
pushing the fragment/packet values. A sensor that advertises one value but
returns two can be accepted as two, which can corrupt downstream channel
alignment.

Evidence:

- `crates/sdi12-recorder/src/lib.rs:790`
- `crates/sdi12-recorder/src/lib.rs:913`

Likely fix direction:

- Treat over-count data as invalid or add an explicit truncation/error policy.
- Prefer an error before returning more values than the measurement status
  advertised.
- Add ASCII and binary regression tests where a sensor over-returns in one
  fragment/packet.

## Minor

### Metadata parameter `_000` is accepted

Source: Codex and Claude.

`MIN_METADATA_PARAMETER` is `1`, and spec tables use `_001..=_999`, but
`Command::validate` and `parse_command` accept parameter zero.

Evidence:

- `crates/sdi12-core/src/lib.rs:473`
- `crates/sdi12-core/src/lib.rs:671`

### CRC ASCII decoder accepts high-bit bytes in characters 2 and 3

Source: Codex and Claude.

`decode_crc_ascii` checks the first CRC character upper bound but only lower
bounds bytes 1 and 2. The encoder emits `0x40..=0x7f` for those bytes.

Evidence:

- `crates/sdi12-core/src/lib.rs:1792`

### Binary packet reader should bound claimed payload size before reading it

Source: Claude-only, locally plausible.

`read_binary_response` reads `packet_size + 2` bytes before parsing. If the
size field is corrupted above the buffer capacity, this can surface as
`Protocol(TooLong)`, which the retry classifier treats as non-retryable. A
corrupted size that exceeds the SDI-12 1000-byte payload limit should be
detected before trying to read the whole packet.

Evidence:

- `crates/sdi12-recorder/src/lib.rs:1156`
- `crates/sdi12-recorder/src/lib.rs:2135`
- `crates/sdi12-recorder/src/lib.rs:2250`
- `crates/sdi12-core/src/lib.rs:1547`

### `D10..D999` are accepted outside high-volume ASCII context

Source: Codex-only, locally plausible.

Core parsing accepts all `D` indices up to 999, and the responder can answer
ordinary pending transfers at those indices. The spec's ordinary send-data
range is `D0..D9`; high-volume ASCII extends the range.

Evidence:

- `crates/sdi12-core/src/lib.rs:662`
- `crates/sdi12-sensor/src/lib.rs:1133`

This may be acceptable at the raw parser layer if context-free parsing is an
intentional design choice, but responder behavior should probably enforce the
pending measurement kind.

### Zero-count started measurements still create a pending transfer

Source: Codex-only.

`respond_measurement_plan` creates pending state for start commands even when
the returned count is zero. A later `D0` can therefore reach handler data paths
instead of being forced to an address-only response.

Evidence:

- `crates/sdi12-sensor/src/lib.rs:1073`

### Parsed extended commands can contain interior `!`

Source: Codex-only.

Command writing rejects interior `!`, but parsing extended command bodies does
not appear to reject it. The spec says `!` can only terminate a command.

Evidence:

- `crates/sdi12-core/src/lib.rs:706`

### Recorder does not enforce or document the post-address-change quiet window

Source: Claude-only.

After `aAb!`, the spec says the sensor is not required to respond to another
command for one second. The sensor runtime models this optional quiet window,
but recorder `change_address` returns immediately and does not document any
caller wait obligation.

Evidence:

- `crates/sdi12-recorder/src/lib.rs:392`
- `crates/sdi12-sensor/src/lib.rs:82`
- `SPEC_COMPLIANCE.md:52`

### `sdi12-bus` carries unused `embedded-io` dependencies

Source: Claude-only.

`sdi12-bus` declares optional `embedded-io` and `embedded-io-async`
dependencies and enables them under `std`, but the bus crate itself does not
reference those traits.

Evidence:

- `crates/sdi12-bus/Cargo.toml:11`

### Polling mode is a trait surface, not yet a recorder/sensor workflow

Source: Codex-only.

`PollingBus` exists, but the implemented high-level workflows are blocking and
async. This is fine for the current slice if documented, but it is not yet the
full opt-in polling execution model described in the implementation plan.

Evidence:

- `crates/sdi12-bus/src/lib.rs:212`

## Notes

- Gemini reported no actionable bugs and considered the implementation mature,
  with honest adapter validation boundaries.
- Claude reported no majors and explicitly thought the break-abort/concurrent
  retention behavior was correct. The spec excerpts and local code inspection
  make the Codex interpretation credible enough to treat those as actionable
  until proven otherwise.
- The adapter posture held up well across all reviewers: bitbang,
  embedded-io, serialport, Linux GPIO, and rppal mostly document their physical
  validation limits instead of overclaiming compliance.
- No reviewer considered the implementation scaffolding-only. All three agreed
  that the core protocol, recorder, sensor, async surface, tests, and adapters
  are substantially implemented.
- Claude suggested adding a combined recorder/responder loopback test. Existing
  scripted fake-bus tests are strong, but a loopback test would catch drift
  between the two state machines.
- Claude noted a few defensive cleanup opportunities:
  - `parse_measurement_kind`'s `allow_parameter_only` flag appears confusing or
    partly dead.
  - `push_fixed_digits` permits `digits == 5`, which can overflow intermediate
    `u16` math in debug if ever called that way.
  - `BinaryPacket::decode_values` uses `unreachable!()` in a parser path that
    could be defensively converted to an error.

## Explicit Answers

1. The implementation materially satisfies a large portion of the SDI-12 spec
   and implementation plan. It is not scaffolding. The review round is not
   clean because the sensor pending-state and recorder over-count findings need
   resolution before claiming spec parity.
2. Tests are generally proving real protocol behavior: spec vectors, property
   tests, fake-time runtime tests, adapter wrapper tests, and trybuild
   capability tests. The missed findings are edge-case gaps, not evidence of
   reward-hacked tests.
3. No fake adapter or misleading hardware-compliance claim was found. Hardware
   stopping points are documented. The polling execution model remains the main
   plan-surface gap.
4. The crate structure and public design are broadly clean and idiomatic:
   `core`/`bus`/`recorder`/`sensor` separation, opt-in adapters, no-std core,
   and feature-gated async. Fixes should be localized rather than architectural.
5. Reviewers had enough context for software review: full extracted SDI-12
   spec, implementation plan, compliance matrix, and code snapshot. Real
   hardware timing/electrical validation remains intentionally outside this
   round.

## Suggested Fix Order

1. Fix and test non-concurrent break-before-service-request abort semantics.
2. Fix and test ready concurrent/high-volume retention across non-data
   same-address commands.
3. Decide recorder over-count policy and add ASCII/binary regression tests.
4. Fix consensus parser/CRC issues: metadata `_000`, CRC upper bounds.
5. Triage the remaining minors and update `SPEC_COMPLIANCE.md`.
6. Run another three-model review round after fixes.
