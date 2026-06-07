# sdi12-sim Spec Review Round 6

Date: 2026-06-07

Source: review workflow run against `docs/sdi12-sim.md` after round 5
checklist clarifications, with repository context from `dirgrab`, excluding old
review artifacts, `spec.pdf`, `Cargo.lock`, and `target/`.

Temporary artifacts: `/tmp/sdi12-sim-spec-review6-JDNz9hwg`

Models:

- Codex/GPT via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Result: **clean**. All three reviewers had enough context. No major or minor
findings.

## Major Findings

None.

## Minor Findings

None.

## Notes

- The async-closure `Simulation::run` signature is still the trickiest Phase 1
  implementation risk and should be compile-spiked early with borrowed
  `heapless::Vec` buffers.
- Before Phase 2, pin byte-start versus byte-completion timeout semantics around
  unified inbox handling, no-break `D0!`, and mark/idle skipping.
- Clarify during implementation that `handle_command` is public but still a
  prohibited protocol shortcut for the simulator.
- When mapping responder runtime errors, convert `RuntimeError::Bus` directly to
  `SimError` and `RuntimeError::Sensor` through the configured handler error map.
- If serde support is added to `sdi12-bus` rather than using simulator-owned
  representation types, treat that as its own gated lower-crate change.

## Round Status

This is clean pass 1 of the final streak. No spec edits were made after this
round.
