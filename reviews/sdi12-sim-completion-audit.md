# sdi12-sim Completion Audit

**Date:** 2026-06-07  
**Scope:** `docs/sdi12-sim.md` final definition of done and review/acceptance gates  
**Result:** complete for the async simulator plan; deterministic blocking loopback remains reserved, as allowed by the spec

## Requirement Evidence

- Real recorder and responder instances communicate through virtual endpoints for the command
  families implemented by the workspace.
  - Evidence: `crates/sdi12-sim/src/lib.rs` drives `AsyncRecorder<SimEndpoint>` plus real
    `AsyncResponder`/`Responder` tasks through `SimEndpoint`.
  - Evidence: `crates/sdi12-sim/tests/protocol.rs` covers identify, measurements, concurrent,
    verification, continuous, CRC, metadata, extended text, high-volume ASCII, high-volume binary,
    address change/query, retries, contention, and no-hang behavior.
- One recorder and multiple sensors share a virtual multidrop bus.
  - Evidence: `SimulationBuilder::sensor`, heterogeneous sensor tests, duplicate-address contention
    tests, and `public_api_identifies_multiple_sensors`.
- Timing, breaks, idles, service requests, retries, contention, frame modes, high-volume ASCII,
  high-volume binary, and metadata are covered by integration tests.
  - Evidence: simulator protocol tests plus lower recorder/sensor runtime tests under
    `cargo test --workspace --all-features`.
- Fault injection is deterministic.
  - Evidence: `Fault`, `FaultPlan`, stable `SplitMix64V1` scheduling, `FaultPlan::seeded`, and
    `public_fault_plan_seeded_generation_is_stable`.
- Traces are useful, bounded or streamable, and optionally serializable.
  - Evidence: `Trace::in_memory`, `Trace::bounded`, `TraceSink`,
    `Trace::to_best_effort_sink`, `Trace::to_fallible_sink`, `TraceProjection`, and serde tests.
- Scaffolds and conformance helpers support downstream firmware development.
  - Evidence: default `scaffold` feature exports `StaticSensor`, `SlowSensor`,
    `ContinuousSensor`, `WeatherStation`, `HighVolumeSensor`, `FlakySensor`, and `MemoryLogger`;
    non-default `conformance` feature exports software conformance checks and reports.
- The simulator never hangs silently.
  - Evidence: finite default `RunLimits`, `Simulation::run_for`, stalled-future and trace-limit
    tests.
- The simulator does not leak internals in public API.
  - Evidence: public API trybuild gate in `crates/sdi12-sim/tests/public_api.rs`, including
    compile-fail checks for reserved/prohibited future API names.
- The simulator does not claim hardware/electrical validation.
  - Evidence: crate docs document "What This Proves" and "What This Does Not Prove" and point to
    hardware/platform validation docs.

## Acceptance Gates Run

- `cargo fmt --all --check`
- `cargo test -p sdi12-sim --all-features`
- `cargo check --workspace --no-default-features`
- `cargo check -p sdi12-bus --no-default-features`
- `cargo check -p sdi12-recorder --no-default-features`
- `cargo check -p sdi12-sensor --no-default-features`
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test -p sdi12-sim --examples --all-features`
- `cargo doc -p sdi12-sim --all-features --no-deps`
- `cargo check -p sdi12-sim --no-default-features`
- Static search: no forbidden runtime/placeholder matches in protocol/simulator crates.
- Static search: no lower-crate dependency/reference matches back to `sdi12-sim`.
- `git diff --check`

## Review Gate

The async simulator implementation reached two consecutive clean valid review rounds:

- `reviews/sdi12-sim-round15.md`
- `reviews/sdi12-sim-round16.md`

Those rounds were degraded because Claude CLI was unavailable, but Codex/GPT and Gemini both
participated and marked the final implementation clean. The public API trybuild guard was added
after those reviews; it changes tests only and does not alter simulator behavior.

## Reserved Future Work

`BlockingSimulation` remains absent. The spec marks deterministic blocking loopback as preferred but
allows it to remain absent if determinism cannot yet be proven. The trybuild gate asserts that the
reserved blocking name is not accidentally exported as a half-working prototype.
