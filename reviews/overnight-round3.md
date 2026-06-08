# Overnight Plan Review Round 3

Date: 2026-06-08

Scope:

- Post-`reviews/overnight-round2-fixes.md` repository state.
- Extracted `spec.pdf` text.
- Focused repository snapshot covering docs, bus traits, simulator integration
  tests, adapter crates, family bring-up crates, and board notes.
- Lower protocol crates were represented through docs and tests in the review
  prompt; local follow-up inspection verified the specific lower-crate vector
  questions raised by reviewers.

Panel:

- Codex GPT 5.5: succeeded
- Gemini 3.1 Pro via Antigravity: succeeded
- Claude Opus alias: succeeded

## Verdict

Clean.

No P0/P1/P2 blockers, major findings, required fixes, or unresolved
spec/implementation-plan contradictions were found.

Round 3 counts as clean final review pass 1 of 2.

## Consensus

All reviewers agreed that the current state is clean for the overnight
pre-hardware gate:

- The implementation materially satisfies `overnight_plan.md` up to the
  hardware stopping rule.
- Adapter capabilities are honestly represented in type bounds, feature gates,
  docs, and compile-fail coverage.
- Generic semantic GPIO is the right generic-first layer, while concrete timing
  and electrical proof remains hardware-bound.
- Family-level RP/STM32/ESP crates are correctly scoped as opt-in bring-up
  envelopes, not validated peripheral implementations.
- Linux and Raspberry Pi userspace GPIO docs are appropriately cautious about
  scheduling and timing.
- Feature/dependency hygiene remains clean, with target-specific dependencies
  opt-in and host-compatible workspace checks green.

## Resolved Review Notes

### Byte-exact spec vectors

Claude noted that it could not directly verify lower-crate byte-exact spec
vectors because the prompt excluded `sdi12-core`, `sdi12-recorder`, and
`sdi12-sensor` source to keep the panel under context.

Local follow-up inspection confirmed this is not a missing-test issue:

- `crates/sdi12-core/tests/spec_vectors.rs` contains the `OqZ`/`Ipz` CRC
  examples, metadata CRC vector, high-volume binary packet vectors, empty
  invalid binary packet vector, and contextual 35/75-character values-field
  boundary tests.
- `crates/sdi12-core/src/lib.rs` contains matching internal CRC, binary packet,
  and values-field tests.
- `cargo test -p sdi12-core --test spec_vectors --all-features` passed.

### Legacy `protocol.rs` cleanup

Claude noted that some older `protocol.rs` simulator scenarios overlap with the
new named `spec_*.rs` tests.

This is non-blocking for the overnight gate. The coverage map still cites
`protocol.rs` where scenarios are unique or still useful as public API coverage;
cleanup can happen later as a maintainability pass.

### Ordinary values-field boundary

Claude observed that integration tests stress ordinary fragmentation mostly via
handler index, while the byte boundary itself lives in lower-crate tests.

Local inspection confirmed the boundary is covered by `ValuesFieldLimit` tests
and `data_response_values_field_limits_follow_spec_context`.

## Clean-Round Status

Round 3 is the first of two consecutive clean final review rounds.

Next step:

- Run a fresh full-panel Round 4 review against the same repository state. If it
  is also clean with no required fixes, the overnight review gate is satisfied.
