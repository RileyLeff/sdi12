# Overnight Plan Review Round 1

Date: 2026-06-08

Scope:

- `overnight_plan.md`
- extracted `spec.pdf` text
- focused repository snapshot covering docs, bus traits, simulator integration
  tests, adapter crates, family bring-up crates, and board notes

Panel:

- Codex GPT 5.5: succeeded
- Gemini 3.1 Pro via Antigravity: succeeded
- Claude Opus alias: succeeded

Context limitation:

- The review prompt excluded `Cargo.lock`, old review artifacts, simulator
  golden JSON fixtures, and the huge lower-crate source files
  `sdi12-core`, `sdi12-recorder`, and `sdi12-sensor` to keep the full panel
  under context. The public behavior of those crates was represented through
  docs, compliance matrix, integration tests, and local validation output.

## Verdict

All reviewers found no P0/P1/P2 gate-blocking issues.

Consensus:

- The overnight plan is materially satisfied as a pre-hardware gate.
- The simulator integration suite and coverage map are strong evidence for
  software/logical SDI-12 behavior.
- The adapter capability model is honest: byte-stream transports are not
  represented as complete SDI-12 buses.
- The generic semantic GPIO layer is the right reusable abstraction and is real
  implementation, not scaffolding.
- The RP/STM32/ESP crates are profile-only bring-up crates today, but they are
  honestly documented as hardware-bound and do not fake compliance.
- Chip HAL dependencies do not leak into default or generic builds.

## Findings

### Minor: Family profile examples are not board firmware

Codex and Claude both noted that `rp_profile.rs`, `stm32_profile.rs`, and
`esp_profile.rs` only compile-check profile structs. This is acceptable under
the hardware stopping rule, but docs must not describe them as executable board
firmware.

Resolution: no code functionality change required; existing board docs and
platform validation docs identify the hardware-bound implementation gap.

### Minor: `RpPioBus` over-signals a validated PIO bus

Codex and Claude noted that `RpPioBus<L, T> = GpioBus<L, T>` could imply a real
PIO adapter exists. Similar aliases in STM32/ESP were also profile-only.

Resolution: rename bring-up aliases to avoid implying a validated peripheral
implementation exists.

### Minor: Add adapter-level compile-fail coverage

Claude noted that the capability model was structurally enforced, but a direct
adapter-level compile-fail test would better prevent regressions where
`EmbeddedIoBus` accidentally becomes accepted as a full recorder bus.

Resolution: add a trybuild test proving `EmbeddedIoBus` cannot call recorder
workflows because it lacks drive/release/delay/clock capabilities.

### Minor: `TrackedDelayTimer` is synthetic, not a real monotonic clock

Claude noted that the embedded-hal timer helper accumulates requested delays and
therefore under-counts real elapsed time for externally driven break/idle runs.

Resolution: rename it to `SyntheticDelayTimer` and document that it is unsuitable
for responder receive timing; users should provide a real monotonic timer where
receive timing matters.

### Note: Linux/Raspberry Pi userspace bit-banging is likely too soft for data bits

Claude noted that Linux userspace `thread::sleep`/GPIO scheduling should not be
expected to prove 1200-baud bit-period compliance without measurement.

Resolution: sharpen adapter capability and hardware docs to say userspace
bit-bang data timing should be expected to require measurement before any
compliance claim.

### Note: Polling workflow parity remains incomplete

Codex noted polling/nonblocking recorder/sensor workflow parity remains
documented as incomplete. This is not claimed as part of the overnight pass.

Resolution: no change required.

## Clean-Round Status

Round 1 is not counted as a clean final round until the minor fixes above are
applied and re-reviewed.
