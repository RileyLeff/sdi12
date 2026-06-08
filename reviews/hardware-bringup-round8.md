# Hardware Bring-Up Round 8 Review

**Date**: 2026-06-08
**Review Type**: implementation-slice, pre-hardware confirmation
**Backwards Compatibility Matters**: unknown
**Models**: Codex/GPT-family subagent, Gemini 3.1 Pro
**Unavailable**: Claude Opus CLI returned an account usage-limit response
**Degraded**: yes
**Context**: focused hardware bring-up subset, extracted `spec.pdf` text,
hardware bring-up plan/docs, commit `c7cccc8`
**Clean Result**: clean

## Scope

This confirmation round reviewed `c7cccc8 Validate backend-specific bring-up
evidence`, the fix for the Round 7 backend-detail evidence finding.

Reviewers were specifically asked to confirm whether:

- the previous STM32/ESP/RP backend-detail P2 was actually fixed;
- the stricter evidence model introduced awkward API shape, missing docs, or
  new false-confidence paths;
- hardware-facing docs and examples remained honest about the pre-bench
  boundary;
- the implementation materially satisfied the hardware bring-up plan up to the
  point where real physical hardware validation is required.

## Findings

No P0/P1/P2 or major/minor issues.

## Reviewer Results

### Codex/GPT

Clean. Codex confirmed that the previous backend-detail P2 is fixed for STM32,
ESP, and RP. It noted that backend validation is still string-backed, but this
is acceptable for the pre-hardware gate because profile constructors derive
`backend` and `backend_detail` together and the validator rejects mismatched
variants and empty resource strings.

Codex also noted that the STM32/ESP API tightening is compatibility-sensitive
if these crates already had downstream users. With compatibility policy unknown
and this project still in pre-hardware bring-up, Codex treated the cleaner
resource-bearing shape as appropriate rather than blocking.

### Gemini 3.1 Pro

Clean. Gemini verified that `BackendDetail` now has data-bearing STM32/ESP
variants, `backend_detail_is_valid_for_profile` enforces backend/detail
consistency and non-empty resource strings, adapter tests cover non-default
variants, and the RP HIL template is updated.

### Claude Opus

Not counted. The Claude CLI returned an account usage-limit response before
producing a review.

## Validation Already Run

- `cargo fmt --all --check`
- `git diff --check`
- `cargo test -p sdi12-bringup --all-features`
- `cargo test -p sdi12-adapter-embassy-stm32 --all-features`
- `cargo test -p sdi12-adapter-esp --all-features`
- `cargo run -p sdi12-adapter-esp --example esp_bringup --all-features`
- `cargo run -p sdi12-adapter-embassy-stm32 --example stm32_bringup --all-features`
- `cargo run -p sdi12-adapter-embassy-rp --example rp_bringup --all-features`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-uart`

## Remaining Boundary

The remaining work is physical bench validation: flashing the target boards,
wiring an SDI-12 interface circuit, capturing timing/electrical evidence, and
recording real `BringupEvidence` for recorder and sensor roles.
