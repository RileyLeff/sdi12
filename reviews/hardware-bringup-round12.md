# Hardware Bring-Up Round 12

Date: 2026-06-08

Review panel: Codex/GPT and Gemini. Claude was intentionally excluded per
Riley's review preference.

Context: focused follow-up review of commit `c022343` after Round 11 fixes.

## Result

Not clean on the first pass because Codex found one real regression. Gemini
reported clean with non-blocking hardware-boundary caveats.

## Finding

- Major: `Recorder::abort_measurement` and `AsyncRecorder::abort_measurement`
  used `send_break()` as a standalone abort pulse. After the Round 11 change,
  `send_break()` leaves the bus actively marking instead of releasing it, so
  aborting a pending measurement could keep the recorder driving the line.

## Fix

- Added explicit `release_line()` calls after the abort break in both blocking
  and async recorder abort paths.
- Extended blocking and async abort tests to assert the final bus operation is
  `WriteOp::Release`.

## Validation

- `cargo fmt --all --check`
- `cargo test -p sdi12-recorder --all-features abort_measurement`
- `cargo check --workspace --no-default-features`
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- RP2040 recorder USB-supervised target build.
- RP235x sensor USB-supervised target build.
- STM32 NUCLEO-H7S3L8 recorder preflight target build.
- ESP32-S3 recorder preflight release target build.

## Boundary

The software-side review finding is fixed. Real board validation is still the
next gate for electrical release, timing captures, and owned board-to-board
traffic.
