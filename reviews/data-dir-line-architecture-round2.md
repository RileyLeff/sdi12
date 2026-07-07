# DATA+DIR line architecture review — round 2 (greenfield constraint)

Reviewer: Claude (Fable 5). Follow-up to round 1 with the constraint made
explicit: unreleased greenfield code, breaking API/crate changes welcome if they
produce the best long-term architecture. Round 1's layering recommendation
stands; this round changes three things it was too conservative about and
answers the Rev B PCB question.

Implementation notes in this doc are written for a separate implementing agent;
they assume round 1 (`data-dir-line-architecture-round1.md`) has been read.

## Q1. Rename/restructure `sdi12-adapter-gpio` now? — YES, and go further

Do both halves, now, while it's free:

**1a. Move the line contracts into `sdi12-bus`** (a `line` module):
`SemanticLine`, `Timer`, `LevelMapping`, `GpioLevel`, plus the new
`DirectionPin` and `DataDirLine` from round 1. Rationale:

- `sdi12-bus` is already *the* contracts crate (capability traits, `LineState`,
  timing constants, provenance, `FakeBus`). The line contract is the same kind
  of thing one tier down, and it's dep-free, so the move costs nothing.
- Today five platform crates (`esp`, `embassy-rp`, `embassy-stm32`,
  `linux-gpio`, `rppal`) depend on `sdi12-adapter-gpio` *just to implement
  `SemanticLine`* — implementing a contract shouldn't pull in an engine. After
  the move, platform crates depend only on `sdi12-bus` for every contract they
  implement, and on the engine crate only when they actually construct a bus.
- `DataDirLine` belongs with the contracts, not the engine: it is a dep-free
  line combinator, useful to any line implementer, and `sdi12-bus` already
  ships concrete helpers (`FakeBus`), so this isn't a purity violation.

Keep the name `SemanticLine` — it says exactly the right thing (semantic
marking/spacing states, not electrical levels), and `sdi12_bus::line::SemanticLine`
reads well.

**1b. Rename the engine crate and absorb its sibling.** What remains of
`sdi12-adapter-gpio` is `GpioBus`, `StdTimer`, the embedded-hal helpers, and
provenance consts — a software-timed bit-bang bus engine. Rename it
**`sdi12-bitbang`**, and **retire `sdi12-adapter-bitbang`** into it: the
TX-only `OutputPin + DelayNs` adapter is functionally a strict subset of
`GpioBus` over the existing `DriveMarkingLine` helper, and keeping two crates
whose names differ only by "adapter-" invites exactly the "sounds more complete
than it is" confusion `docs/adapter_capabilities.md` warns about. Fold its
TX-only convenience constructor in as a documented mode, port its proptest
suite, delete the crate. One less row in the capability matrix, one less
`0.1.0` to explain forever.

Platform crates keep their `sdi12-adapter-*` names — they genuinely are
adapters. Net crate diff: −1 crate, one rename, one module move.

## Q2. Is `DataDirLine<L, D>` still the right final abstraction? — Yes, with two trait additions that future-proof the family

The PHY family enumerated in the question sorts into two tiers, and only one of
them belongs under `SemanticLine`:

- **Software-timed lines** (one-pin high-Z, DATA+DIR, TX/RX/OE split-sense):
  these are `SemanticLine` implementations. One-pin lines exist; `DataDirLine`
  is round 1; a split-sense `TxRxOeLine` is a ~40-line sibling **written when
  Rev B hardware exists, not before**. Its shape is trivial (drive = OE̅ active
  + TX level; release = OE̅ inactive; sample = read RX — always valid), which is
  itself an argument for the Rev B topology (Q3).
- **Peripheral engines** (PIO, RMT, USART, DMA): these are *not* lines and must
  not be forced under `SemanticLine` — reducing a PIO waveform engine to
  drive/release/sample would discard the hardware timing that justifies its
  existence. They stay where they are: direct implementations of the bus
  capability traits, with direction control at their own drive/release seams
  (Q6). The two-tier architecture is the answer to "how do all of these fit one
  family": they don't fit one *trait*, they fit one *tower*.

Two small breaking additions to `SemanticLine` now, so the whole family fits
without a later break:

```rust
pub trait SemanticLine {
    type Error;

    /// True if `sample()` observes the physical bus through a sense path
    /// independent of the drive path (e.g. a split TX/RX front-end), so it
    /// remains meaningful during this line's own transmit. False for one-pin
    /// lines (read-back of own drive) and DATA+DIR translators (host side is
    /// disconnected from the bus while transmitting).
    const OBSERVES_BUS_WHILE_DRIVING: bool = false;

    fn drive(&mut self, state: LineState) -> Result<(), Self::Error>;
    fn release(&mut self) -> Result<(), Self::Error>;
    fn sample(&mut self) -> Result<LineState, Self::Error>;

    /// What `release()` physically does. Lets composers validate their
    /// requirements at construction time and feeds provenance reporting.
    fn release_behavior(&self) -> ReleaseProvenance;
}
```

- `OBSERVES_BUS_WHILE_DRIVING` is a *structural* fact (is the sense path
  independent?), knowable at compile time — it does not smuggle a timing claim
  past the provenance system. It is what lets `GpioBus` later grow per-bit echo
  verification / genuine TX-time collision detection for split-sense lines,
  compile-time gated, without touching the trait again.
- `release_behavior()` is the Q5 answer (below): it makes
  `DataDirLine::new` able to reject a drive-marking inner line at
  construction, and it lets provenance constants be derived instead of
  hand-matched per adapter.

`sample()` doc contract from round 1 (may reflect own drive while driving)
stays, now with the const telling you which lines transcend it.

## Q3. Should the long-term preferred adapter be TX/RX/OE̅ instead of DATA+DIR? — Yes

Codex's strategic instinct is correct. Canonize a **split** front-end as the
Rev B / gold-standard topology:

```
MCU TX  ──────► 74AHCT1G125 (VCC=5V, OE̅) ──► 1.5k ──┬──► BUS_DATA
MCU OE̅  ──┬───► (pull-up to VLOGIC = fail-safe hi-Z) │
          100k                                        200k pulldown, slew C, TVS
MCU RX  ◄────── 74LVC1G17 schmitt (VCC=VLOGIC, 5.5V-tolerant input) ◄──┘
```

Part choices matter and are not interchangeable:

- **TX: 74AHCT1G125** — TTL input thresholds (V_IH = 2.0 V at VCC = 5 V), so a
  3.3 V GPIO drives it directly; true tri-state via OE̅. (A plain LVC gate at
  VCC = 5 V has V_IH ≈ 3.5 V — marginal/broken for 3.3 V logic. This is why the
  1T45 exists on Rev A; AHCT solves it unidirectionally.)
- **OE̅ pull-up to VLOGIC, not +5V** — OE̅ only needs ≥ 2.0 V for hi-Z, and a
  5 V pull-up would back-feed a released 3.3 V MCU pin. Pull-up = fail-safe
  release, replacing Rev A's DIR pulldown role.
- **RX: 74LVC1G17 (schmitt)** — LVC inputs are 5.5 V-tolerant above VCC, so it
  level-shifts 5 V bus → 3.3 V for free. The schmitt trigger is **essential,
  not a nicety**: the spec's ≤ 1.5 V/µs slew limit means edges spend ~2.5 µs
  crossing the undefined 1.0–3.5 V region — a non-hysteretic buffer (or a bare
  resistor divider into a GPIO) can chatter there. Do not value-engineer this
  into a divider.

Scoring it against the question's criteria:

| Criterion | DATA+DIR (Rev A) | TX/RX/OE̅ (Rev B) |
|---|---|---|
| Contention/echo detection | structurally blind during TX | RX always sees the bus, incl. own TX — per-bit echo verify possible |
| UART/USART/DMA friendliness | needs pin-mux tricks or single-wire half-duplex modes | TX→UART_TX, RX→UART_RX natively; OE̅ toggled at existing drive/release seams |
| Host-pin fights | possible by construction (bidirectional pin, no OE on 1T45) | impossible — no bidirectional node exists |
| Firmware invariants | matched-level handoff + `driving` flag + hi-Z discipline | `release() = OE̅ high`. That's the whole invariant. |
| MCU pins / connector | 2 (4-pos) | 3 (5-pos: GND · VLOGIC · TX · RX · OE̅) |
| Sensor wake | DATA input as wake source | RX as wake interrupt, always valid |

The only Rev A win is one pin and one fewer gate. So:

- **Rev B = TX/RX/OE̅.** It deletes the entire class of invariants round 1
  spent its hardest thinking on, composes with every peripheral engine
  natively, and upgrades the diagnostics/evidence story from "blind while
  transmitting" to "self-verifying."
- **Keep Rev A as a product, not a stepping stone.** It is fabbed, it is
  spec-compliant, it is the minimal 2-pin module for pin-starved hosts, and —
  decisively — supporting *both* boards under the same `SemanticLine` trait
  with zero protocol changes is the living proof that the abstraction is
  right. `DataDirLine` is not throwaway work; it is the driver for a board
  that will keep existing.
- Do not canonize the adapter API around either board. The API is already
  board-agnostic; that was the point.

## Q4. Rev B mitigations *if iterating the DATA+DIR design* — ranked

If a minimal-delta Rev B of the 1T45 board happens (instead of, or before, the
split topology):

1. **Test pads — unconditional yes.** `BUS_DATA`, `MCU_DATA`, `DIR`, `+5V`,
   `VLOGIC`, `GND`, plus a second GND pad spaced for a scope ground spring.
   For a board whose validation plan is "scope the turnarounds," pads are
   part of the product. (Add these to the split-topology Rev B too:
   `BUS_DATA`, `TX`, `RX`, `OE̅`, rails.)
2. **~470 Ω series resistor on MCU_DATA — yes.** Caps A-side contention to
   ~7 mA if firmware ever drives against the translator (bug, handoff window,
   debugger-halted CPU with stale pin state). Signal cost is nil: the A side
   sees only CMOS input capacitance (τ ≈ ns). Not needed on DIR (drives a CMOS
   input; nothing can fight it).
3. **Always-on B→A sense tap — this is the fork in the road.** An LVC1G17 from
   `BUS_DATA` to a new RX pin is exactly the high-value add Codex identified —
   but note that DATA+DIR+RX is 3 pins and 2 ICs, i.e. the cost of the split
   topology while keeping the bidirectional-pin invariants. If you're willing
   to spend the pin and the gate, spend them on TX/RX/OE̅ and get rid of the
   invariants too. Add the tap only if Rev B must stay connector-compatible
   with Rev A firmware.
4. **DIR pulldown: 100 k is fine.** CMOS input leakage is nA–µA; the pulldown
   only has to win against a floating pin, and it does. Going to 47 k is
   harmless cheap insurance (costs 70 µA only while transmitting); going much
   lower buys nothing. Low priority.
5. **Connectors: silkscreen, not keying.** Breadboard/header compatibility was
   a deliberate Rev A choice; keyed housings break it. Mitigate swap risk with
   loud silkscreen on both faces (pin names + "BUS"/"MCU"), different
   positions (4-pos vs 2-pos already differ), and the fact that the TVS/200k
   side is field-survivable. Revisit keying only for a field-deployment SKU.
6. **Slew cap: already right.** 0603 footprint, stuff-or-DNP at assembly,
   bench-tune per `main.ato` comments. No change needed.

## Q5. Marker traits for "true high-Z release," given breaking is allowed? — Still no; do constructor-time validation instead

Re-examined honestly under the greenfield constraint, because the calculus
*could* change — and it mostly doesn't:

The problem with a `TrueHighZRelease` marker trait is not churn-aversion, it's
**honesty**: `ReleaseMode` is a *runtime* value on every platform line
(`EspHalLine`, `EmbassyRpLine`, …). A marker on the *type* is a lie for the
drive-marking-configured instance of that same type. To make the marker
truthful you'd have to split release mode into the type system —
`EspHalLine<'d, InputRelease>` vs `EspHalLine<'d, DriveMarking>` — across all
five platform crates, propagating a type parameter through every bus alias,
constructor, firmware binary, and doc example, to prevent a misuse that:

- the platform `phy_*` convenience constructors make unreachable,
- is electrically survivable (especially with Q4's series resistor), and
- is caught on first bench contact (a never-released bus fails every response
  window, and the evidence harness's release check names it).

That trade is bad even at greenfield prices. The better tool is the one Q2
already adds: **`SemanticLine::release_behavior()`**, checked once at
composition time:

```rust
impl<L: SemanticLine, D: DirectionPin> DataDirLine<L, D> {
    pub fn new(data: L, dir: D) -> Result<Self, DataDirConfigError<...>> {
        if data.release_behavior() != ReleaseProvenance::HighImpedance {
            return Err(DataDirConfigError::InnerLineMustReleaseHighZ);
        }
        // ... round-1 init (DIR to receive first, then release DATA)
    }
}
```

One runtime branch at init, zero generics tax, error at the first moment the
invariant is checkable, and the same method feeds provenance reporting.
Documentation + safe constructors + the wire-model test remain the enforcement
stack; this closes the hand-assembly gap they left. (General principle worth
recording: in this codebase, type-level encoding is for *structural* facts —
`OBSERVES_BUS_WHILE_DRIVING` — and runtime evidence is for *behavioral* claims.
"This instance releases to high-Z" is behavioral.)

## Q6. Peripheral (PIO/RMT/DMA) direction control first-class now? — No; reserve the seams now, implement on evidence

Keep it phase 2, for reasons that are about sequencing risk, not effort
savings:

- **The board is unproven.** The first hardware truth about the PHY comes from
  the `GpioBus` path (`DataDirLine` over existing platform lines) against the
  legacy 5 V logger/sensor — days of work on an already-benched harness.
  Building PIO side-set DIR before the board has passed that gate risks
  debugging two new layers at once with a scope as the only oracle.
- **PIO side-set DIR invalidates evidence.** Changing the PIO programs changes
  the binary waveform engine whose current state is target-checked and
  bench-smoked; re-validation is part of its cost. Pay it once, deliberately,
  not as a rider on the board bring-up.
- **What to do *now* instead (cheap, unblocks phase 2 as pure implementation):**
  reserve a side-set slot in the RP PIO program layout and document DIR's hook
  points — RP: `drive_line`/`release_line` next to the existing
  `set_pin_dirs` calls (interim GPIO DIR), side-set later; ESP RMT:
  `prime_released()`/`finish_local_tx()`; STM32 composite: the Flex TX half is
  just `DataDirLine`, USART RX tap unchanged.
- **One promotion rule:** if the production sensor target is the ESP RMT async
  path (the June 2026 smoke trajectory suggests it is), schedule RMT DIR
  gating as phase 1.5 — immediately after the GPIO-path board validation
  passes, before broader rollout.
- **Strategic footnote that dissolves most of this question:** on the Rev B
  TX/RX/OE̅ topology, "peripheral direction control" stops being interesting —
  UART TX/RX map to dedicated pins and OE̅ is one GPIO toggled at seams every
  engine already has. The hard version of Q6 is a DATA+DIR-shaped problem.

## Decisive summary (the pre-publication punch list)

API/crates — do now, in this order:
1. Move `SemanticLine`, `Timer`, `LevelMapping`, `GpioLevel` + new
   `DirectionPin`, `DataDirLine` into `sdi12-bus::line`; add
   `release_behavior()` (required method) and `OBSERVES_BUS_WHILE_DRIVING`
   (defaulted const) to `SemanticLine`.
2. Rename `sdi12-adapter-gpio` → `sdi12-bitbang`; retire
   `sdi12-adapter-bitbang` into it (port its TX-only constructor + proptests).
3. Implement `DataDirLine` per round 1 (matched-level handoff, `driving` flag)
   plus the Q5 constructor validation; land the invariant property test and
   the wire-model golden-waveform test with it.
4. Platform `phy_data_dir_bus` constructors + `*-gpio-phy` firmware bins;
   update `docs/adapter_capabilities.md` (incl. retired-crate row and the
   TX-time contention-blindness note).
5. Reserve PIO side-set slot + document DIR seams (no implementation).

PCB — before calling the PHY adapter "final":
6. Bring up Rev A as-is against the legacy 5 V pair; it ships as the minimal
   2-pin module.
7. Design Rev B as TX/RX/OE̅ (74AHCT1G125 + 74LVC1G17 schmitt; OE̅ pull-up to
   VLOGIC; front-end network unchanged; 5-pos MCU connector; test pads on
   everything). This is the long-term reference adapter and the one the
   evidence harness can someday verify per-bit.
8. If a stopgap DATA+DIR Rev B happens anyway: test pads + 470 Ω on MCU_DATA,
   skip the rest.
