# Hardware Bring-Up Round 7 Review

**Date**: 2026-06-08
**Review Type**: implementation-slice, pre-hardware confirmation
**Backwards Compatibility Matters**: unknown
**Models**: Codex/GPT-family subagent, Gemini 3.1 Pro
**Unavailable**: Claude Opus CLI returned an account usage-limit response
**Degraded**: yes
**Context**: focused hardware bring-up subset, extracted `spec.pdf` text,
hardware bring-up plan/docs, commit `a6c74ad`
**Clean Result**: not clean

## Scope

This round reviewed the hardware-facing code and docs after
`a6c74ad Tighten bring-up evidence gates`.

The reviewers were asked to check whether the project was ready for physical
board bring-up without overclaiming hardware validation. The prompt focused on:

- SDI-12 spec and timing/electrical honesty;
- RP PIO source-ready programs and stated stop-bit/framing boundary;
- STM32 and ESP profile/evidence facades;
- generic GPIO, bitbang, packed-UART, serial, Linux GPIO, and Raspberry Pi
  adapters;
- bring-up evidence strength against false confidence before bench validation;
- docs/examples clarity around simulator, fake bus, source-ready adapter blocks,
  and hardware-validated behavior.

## Findings

### P2: Backend Detail Was Present But Not Semantically Checked

Codex found that `BringupEvidence::missing_required_fields` only required
`profile.backend_detail.is_some()` for MCU boards. That caught missing detail,
but did not ensure the detail matched the selected backend or contained the
exact resources promised by the docs.

Examples:

- STM32 exposed `UsartGpioTimer`, `PackedUartGpioTimer`, and
  `TimerGpioBitbang`, but every evidence profile emitted a USART/timer detail,
  including pure timer/GPIO bitbang profiles.
- ESP exposed `UartGpioTimer`, `PackedUartGpioTimer`, and `RmtGpio`, but every
  profile emitted a combined UART/RMT detail. An RMT profile could pass with
  `rmt_channel: None`, and UART/timer profiles had no timer detail.

This weakened the evidence gate because a later bench record could satisfy the
presence check while omitting or mislabeling exact backend resources.

### Minor: RP Recorder HIL Template Missed Backend Detail

Codex also found the ignored RP recorder HIL entrypoint template still built an
`RpPico` `HardwareProfile` with `.with_backend("PIO0 SM0")` but no matching
`BackendDetail::RpPio`. The ignored fake-smoke test did not fail, but copying
the template into real bench work would immediately fail the new evidence gate.

## Reviewer Results

### Codex/GPT

Not clean. Codex reported the P2 backend-detail consistency issue and the minor
stale RP HIL template issue. It otherwise agreed that the hardware bring-up
plan was materially implemented up to the physical hardware boundary and that
the docs were honest about unvalidated behavior.

### Gemini 3.1 Pro

Clean. Gemini found no blockers and considered the code ready for physical
hardware bring-up, with only compatibility questions around strict versus
permissive timing and UART fallback policy.

### Claude Opus

Not counted. The Claude CLI returned an account usage-limit response before
producing a review.

## Fix Commit

Fixed by `c7cccc8 Validate backend-specific bring-up evidence`.
