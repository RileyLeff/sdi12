# Overnight Plan Review Round 2

Date: 2026-06-08

Scope:

- Post-`reviews/overnight-round1-fixes.md` repository state.
- Extracted `spec.pdf` text.
- Focused repository snapshot covering docs, bus traits, simulator integration
  tests, adapter crates, family bring-up crates, and board notes.

Panel:

- Codex GPT 5.5: succeeded
- Gemini 3.1 Pro via Antigravity: succeeded
- Claude Opus alias: succeeded

## Verdict

No P0/P1/P2 blockers were found.

Round 2 confirmed:

- Round 1 fixes materially addressed the prior issues.
- `SyntheticDelayTimer` now reads as synthetic and receive-timing limited.
- `EmbeddedIoBus` capability boundaries are represented in trybuild coverage.
- Family bring-up crates now use `*BringupBus` aliases rather than names that
  imply validated peripheral implementations.
- Linux/Raspberry Pi userspace bit-bang timing caveats are clearer.

## Findings

### Minor: Board guide build commands look directly runnable

Codex noted that the `examples/hardware/*` build commands could be read as
copy-paste runnable workspace commands, even though concrete board binaries do
not exist yet.

Resolution: clarify that the snippets are future board-binary templates and
list the missing board-binary pieces.

### Minor: Stale integration coverage test name

Claude noted that `docs/integration-test-coverage.md` cited
`spec_traces::golden_identify_static_sensor_matches_committed_projection`, which
does not exist. The actual golden test is
`spec_traces::golden_trace_projections_match_committed_fixtures`.

Resolution: update the coverage map reference.

### Note: `EmbeddedIoBus` compile-fail test was not visible in Claude context

Claude could not verify the new trybuild case because `sdi12-recorder` source
was excluded from the review prompt to keep the full panel under context. Local
validation confirmed the test is wired into `cargo test -p sdi12-recorder --test
capabilities`.

## Clean-Round Status

Round 2 is blocker-clean but is not counted as one of the two final consecutive
clean rounds because minor doc fixes were applied afterward.
