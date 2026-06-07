# sdi12-sim Spec Review Round 3

Date: 2026-06-07

Source: review workflow run against `docs/sdi12-sim.md` after round 2
clarifications, with repository context from `dirgrab`, excluding old review
artifacts, `spec.pdf`, `Cargo.lock`, and `target/`.

Temporary artifacts: `/tmp/sdi12-sim-spec-review3-7KCjjsr8`

Models:

- Codex/GPT via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Result: **not clean**. Codex reported one major finding. Claude and Gemini
reported clean, but Claude's notes identified the same responder-future
lifecycle risk.

## Major Findings

### 1. Pending responder operation futures could be dropped and recreated

Source: Codex; corroborated by Claude note.

The responder-driver contract said the implementation could create short-lived
`serve_one` or service-request futures during each driver turn. The real async
responder stores partial protocol progress inside those futures across awaits,
including command buffers and pending reads. Dropping a pending future would
lose partial command state, orphan wake dependencies, and break no-break or
multi-byte command handling while still appearing to use the real responder.

Resolution: rewrote the responder-driver contract to require that once a
responder operation future returns `Poll::Pending`, the same operation is polled
to completion unless an explicit cancellation-safe responder API says otherwise.
The spec now lists acceptable implementation shapes: a long-lived owning
per-endpoint task future, a cancellation-safe step API in `sdi12-sensor`, or
another compile-tested design proving pending operations are not dropped.

## Minor / Notes Folded In

- Reworded the workspace `--no-default-features` statement so it no longer
  claims `sdi12-sim` cannot affect workspace feature unification.
- Required `TraceProjection` serde to use simulator-owned stable representation
  types or an explicit `sdi12-bus/serde` feature, and to forward
  `sdi12-core/serde`.
- Pinned break/no-break dispatch to the simulator's ordered wire/event queue,
  with a single ordered per-endpoint inbox shared by `wait_for_break`,
  `wait_for_idle`, `wait_for_event`, and `read_byte`.
- Distinguished latest safe service-request emission from earliest-ready time;
  service-request emission must start early enough for the three-byte service
  request to complete before the advertised `ttt` deadline.
- Specified default handler-error policy as aborting the current `run` through
  the configured handler error map.
- Moved configurable `SelfEchoMode` into Phase 2.
- Reworded no-hang tests to accept either `Stalled` or `RunLimits` exhaustion as
  diagnostic no-hang outcomes.
