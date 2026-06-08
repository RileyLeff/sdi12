# Overnight Plan Review Round 4

Date: 2026-06-08

Scope:

- Post-`reviews/overnight-round3.md` repository state.
- Extracted `spec.pdf` text.
- Focused repository snapshot covering docs, bus traits, simulator integration
  tests, adapter crates, family bring-up crates, and board notes.
- Included `crates/sdi12-core/tests/spec_vectors.rs` explicitly so reviewers
  could verify the byte-exact lower-crate CRC and binary packet vectors raised
  as a context caveat in Round 3.

Panel:

- Codex GPT 5.5: succeeded
- Gemini 3.1 Pro via Antigravity: succeeded
- Claude Opus alias: succeeded

## Verdict

Clean.

No P0/P1/P2 blockers, major findings, required fixes, or unresolved
spec/implementation-plan contradictions were found.

Round 4 counts as clean final review pass 2 of 2. The overnight pre-hardware
review gate is satisfied.

## Consensus

All reviewers agreed that the repository is clean for the overnight
pre-hardware gate:

- The implementation materially satisfies `overnight_plan.md` as far as
  possible without hardware.
- Core behavior is backed by real parser/recorder/sensor state machines, spec
  vectors, and simulator integration tests rather than scaffold-only demos.
- Adapter capability claims are honest and enforced through docs, type bounds,
  and compile-fail tests.
- Generic semantic GPIO behavior is fake-time tested while physical timing and
  electrical proof remain explicitly hardware-bound.
- Family-level RP/STM32/ESP crates are correctly scoped as opt-in bring-up
  profiles and do not claim validated PIO/USART/RMT implementations yet.
- Hardware validation procedures and stopping rules are clearly documented.

## Findings

### Minor: Cross-platform host-adapter CI could be broader

Claude noted that the macOS/Windows CI matrix currently focuses on simulator
cross-platform determinism, while full workspace all-feature validation runs on
Ubuntu. A future CI hardening pass could add macOS/Windows checks for host
adapters such as `sdi12-adapter-serialport`.

Resolution: record as non-blocking future CI work. The user explicitly deferred
CI specifics for later, and this does not affect the overnight pre-hardware
gate.

### Minor: `SPEC_COMPLIANCE.md` is intentionally conservative

Codex noted that some rows remain marked `Partial` even when simulator coverage
now proves the software-logical portion. This avoids overclaiming hardware
proof, but can make the pre-hardware state look less complete than the coverage
map shows.

Resolution: keep as a future documentation polish item. The current
conservative labeling is safer than overstating hardware compliance, and
`docs/integration-test-coverage.md` provides the detailed software evidence.

## Notes

- Claude recorded that it could not directly inspect lower-crate source from
  its review environment, but it could inspect the included core spec-vector
  tests and judged the evidence sufficient for this gate.
- The family bring-up crates remain profile-only until real hardware validation
  produces concrete PIO/USART/RMT implementations. This is documented and
  expected under the hardware stopping rule.
- Literal PDF transcript coverage exists at the core byte-vector layer; the
  simulator integration suite asserts spec-consistent semantic and wire
  behavior rather than replaying every PDF transcript verbatim.

## Clean-Round Status

Round 4 is the second consecutive clean final review round.

The review gate for `overnight_plan.md` is satisfied. Remaining hardware-facing
work can now move to physical bring-up and validation.
