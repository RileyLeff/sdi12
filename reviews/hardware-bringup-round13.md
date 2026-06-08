# Hardware Bring-Up Round 13

Date: 2026-06-08

Review panel: Codex/GPT and Gemini. Claude was intentionally excluded per
Riley's review preference.

Context: focused follow-up review of the hardware handoff docs and CI after
commit `cdbe397` added `examples/hardware/first_bench_runbook.md` and switched
CI facade checks to chip-specific RP/STM32 features.

## Result

Not clean on the first pass. Gemini reported clean with one RP235x flash-command
polish note. Codex found one real mismatch between the new runbook and the RP
firmware smoke workload.

## Findings

- Major: the new first owned-pair gate said metadata and high-volume commands
  were part of the first RP pass, but `rp_pico_recorder` still used
  `RecorderSmokeOptions::standard`, which skips metadata, high-volume ASCII,
  and high-volume binary. The evidence checker would therefore allow the run to
  pass without exercising the command families the runbook claimed.
- Minor: `first_bench_runbook.md` mentioned Pico 2 / 2 W builds, but its flash
  commands only showed RP2040 paths and `--chip RP2040`.
- Note: RP firmware startup logs hard-coded `RP2040`, which could contaminate
  copied evidence for RP235x/Pico 2 runs.

## Fix

- Switched `rp_pico_recorder` to `RecorderSmokeOptions::full` so the first
  owned-pair recorder firmware attempts metadata, high-volume ASCII, and
  high-volume binary against `BringupDemoSensor`.
- Updated `first_bench_runbook.md` and `pre_hardware_readiness.md` to describe
  the first owned-pair recorder run as `RecorderSmokeOptions::full`.
- Added RP235x `probe-rs --chip RP2350` flash commands to the first bench
  runbook.
- Made RP waveform, recorder, and sensor startup logs identify RP2040 versus
  RP235x based on the selected firmware feature.

## Validation

- `cargo fmt --all --check`
- `cargo test -p sdi12-bringup --all-features`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --example rp_pico_waveform --no-default-features --features firmware-rp2040-waveform`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --example rp_pico_recorder --no-default-features --features firmware-rp2040-recorder`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --example rp_pico_sensor --no-default-features --features firmware-rp2040-sensor`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --example rp_pico_waveform --no-default-features --features firmware-rp235x-waveform`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --example rp_pico_recorder --no-default-features --features firmware-rp235x-recorder`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --example rp_pico_sensor --no-default-features --features firmware-rp235x-sensor`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --example rp_pico_recorder --no-default-features --features firmware-rp2040-recorder,firmware-usb-supervision`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --example rp_pico_sensor --no-default-features --features firmware-rp2040-sensor,firmware-usb-supervision`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --example rp_pico_recorder --no-default-features --features firmware-rp235x-recorder,firmware-usb-supervision`
- `cargo build -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --example rp_pico_sensor --no-default-features --features firmware-rp235x-sensor,firmware-usb-supervision`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `git diff --check`

## Boundary

This round improves software-side hardware readiness only. Real SDI-12
validation still requires the physical interface circuit, owned boards, and
scope or logic-analyzer captures.
