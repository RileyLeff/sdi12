# Overnight Plan Round 2 Fixes

Fixes applied after `reviews/overnight-round2.md`:

- Updated `docs/integration-test-coverage.md` to reference the actual golden
  trace test:
  `spec_traces::golden_trace_projections_match_committed_fixtures`.
- Clarified board-guide command snippets in:
  - `examples/hardware/rp-pico-family.md`
  - `examples/hardware/stm32-nucleo-h7s3l8.md`
  - `examples/hardware/esp32-s3-wroom-1.md`

Validation after fixes:

- The change is documentation-only. Full workspace validation was already green
  after the Round 1 fixes:
  - `cargo test --workspace --all-features`
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`
  - `cargo check --workspace --no-default-features`

Next review gate:

- Run a fresh overnight review round. If clean with no required fixes, it can be
  the first of the two consecutive clean final rounds.
