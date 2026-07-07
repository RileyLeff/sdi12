# DATA+DIR line architecture review — round 1

Reviewer: Claude (Fable 5). Scope: how to make the `hardware/sdi12-phy/` DATA+DIR
adapter a first-class regime alongside the one-wire logic-level harness, without
duplicating protocol logic. Inputs: full read of `sdi12-bus`, `sdi12-adapter-gpio`,
all ten adapter crates, `sdi12-recorder`/`sdi12-sensor` trait bounds, `sdi12-sim`,
`sdi12-bringup`, `hardware/sdi12-phy/{main.ato,README.md}`, `docs/hardware.md`,
`docs/adapter_capabilities.md`.

## 0. Framing correction

The question as posed ("should the core trait stay drive/release/sample?")
slightly misstates the current architecture, and the misstatement matters:

- **`SemanticLine { drive, release, sample }` is not the core abstraction.** It
  lives in `sdi12-adapter-gpio` and is the contract of the *software bit-bang
  PHY engine* (`GpioBus`) only. PIO, RMT, UART, and serialport adapters never
  touch it — they implement the `sdi12-bus` capability traits directly.
- **The protocol cores' actual contract** is the `sdi12-bus` capability-trait
  tower (`DriveLine`, `ReleaseLine`, `SendBreak`, `DetectBreak`, `DetectIdle`,
  byte I/O, `Delay`, clock), composed into `BlockingRecorderBus` /
  `BlockingResponderBus` / `Async*` via blanket impls. `Recorder<B>` and
  `Responder<H>::serve_one<B>` bound on those, nothing lower.

So the repo already has the two-level answer the prompt is fishing for: a
protocol-facing capability layer, and below it a per-family PHY seam
(`SemanticLine` for bit-bang; each peripheral adapter's own drive/release seam
otherwise). The DATA+DIR design question is therefore *narrow*: where below the
capability layer does the DIR pin live, and how is its invariant enforced?

## 1. Diagnosis: is drive/release/sample sufficient?

**Yes — for both regimes, with two contract clarifications.** The board's
firmware contract collapses exactly into the existing semantics:

| SemanticLine op | one-wire harness | sdi12-phy (SN74LVC1T45) |
|---|---|---|
| `drive(state)` | pin output at mapped level | DIR=high, DATA output at mapped level |
| `release()` | pin → input/high-Z (or drive-marking) | DATA → input/high-Z **and** DIR=low |
| `sample()` | read pin | read DATA (translator drives it B→A while DIR low) |

No new trait method is needed. DIR is not a semantic concept — it is how one
particular PHY realizes `release`. Putting it in the trait would leak a board
into an abstraction that five other backends (Flex pins, PIO pin-dirs, gpiocdev
reconfigure, rppal IoPin, RMT priming) implement without it.

The two clarifications the trait docs need:

1. **`sample()` while driving.** The LVC1T45 is A→B while DIR is high: the host
   cannot observe the bus during its own transmit. This is *already* the de
   facto behavior of one-pin backends (an ESP `Flex` with input-enable on reads
   back its own drive), but the trait doc should say it: *"`sample()` returns
   the line state observable at the host pin; while the line is driven it may
   reflect the driven value rather than independent bus state."* Consequence:
   TX-time contention detection is structurally impossible through this PHY —
   document `BusContention` as not detectable during own transmit (provenance
   already has the vocabulary for this).
2. **`release()` must be a true release for this PHY.** `ReleaseMode::DriveMarking`
   composed under a DATA+DIR wrapper would be wrong twice over (it would fight
   the translator on the A side). The two-pin wrapper must own the whole
   release dance; the inner line it wraps must be input/high-Z-capable.

## 2. Proposed shape: `DataDirLine`, a composition, in `sdi12-adapter-gpio`

**No new crate. No new core trait. One new type plus one small trait.**

The decisive observation: every platform already has a one-pin `SemanticLine`
(`EspHalLine`, `EmbassyRpLine`, `EmbassyStm32Line`, `GpiocdevLine`, `RppalLine`)
whose `drive`/`release`/`sample` do exactly what the DATA pin needs. A DATA+DIR
line is that same line **plus** a DIR output, sequenced correctly. So:

```rust
// sdi12-adapter-gpio (no new deps in the core path)

/// Direction control for an external half-duplex transceiver (e.g. the
/// SN74LVC1T45 on the sdi12-phy board, or an RS-485-style DE pin).
pub trait DirectionPin {
    type Error;
    /// Point the transceiver host→bus (board DIR high for sdi12-phy).
    fn set_transmit(&mut self) -> Result<(), Self::Error>;
    /// Point the transceiver bus→host (board DIR low = release/listen).
    fn set_receive(&mut self) -> Result<(), Self::Error>;
}

// Behind the existing `embedded-hal` feature:
pub struct ActiveHighDir<P>(pub P);   // impl DirectionPin for P: OutputPin
pub struct ActiveLowDir<P>(pub P);    // for inverted-DIR transceivers

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum DataDirError<LE, DE> { Data(LE), Dir(DE) }

/// Two-pin (DATA + DIR) semantic line for direction-controlled transceivers.
///
/// Invariant, held by construction: the host DATA pin is only ever
/// output-enabled while DIR is transmit, except for the matched-level
/// handoff instants where both the host pin and the transceiver drive
/// marking (the idle level) simultaneously.
pub struct DataDirLine<L, D> {
    data: L,
    dir: D,
    driving: bool,
}

impl<L: SemanticLine, D: DirectionPin> DataDirLine<L, D> {
    /// `data` must release to input/high-Z (not drive-marking): while DIR is
    /// receive, the transceiver actively drives the host DATA pin from the bus.
    /// Constructor puts the pair into the released/listen state.
    pub fn new(data: L, mut dir: D) -> Result<Self, DataDirError<L::Error, D::Error>> {
        dir.set_receive().map_err(DataDirError::Dir)?;
        let mut line = Self { data, dir, driving: false };
        line.release()?;
        Ok(line)
    }
}

impl<L: SemanticLine, D: DirectionPin> SemanticLine for DataDirLine<L, D> {
    type Error = DataDirError<L::Error, D::Error>;

    fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
        if !self.driving {
            // Matched-level handoff (released -> driving):
            // 1. enable the host driver at MARKING — the level the transceiver
            //    is already driving toward the host while the bus idles low,
            //    so the brief overlap is a same-level, zero-contention window;
            // 2. flip DIR — the transceiver's B side starts driving the bus at
            //    marking, which is where the 200k pulldown already holds it,
            //    so the bus sees no edge;
            // 3. only then drive the requested state.
            self.data.drive(LineState::Marking).map_err(DataDirError::Data)?;
            self.dir.set_transmit().map_err(DataDirError::Dir)?;
            self.driving = true;
        }
        self.data.drive(state).map_err(DataDirError::Data)
    }

    fn release(&mut self) -> Result<(), Self::Error> {
        // Reverse handoff (driving -> released): return to marking while still
        // driving (bus settles at idle), flip DIR (B goes hi-Z, pulldown holds
        // the bus; transceiver starts driving host DATA low = same level the
        // host pin is outputting), then float the host pin.
        if self.driving {
            self.data.drive(LineState::Marking).map_err(DataDirError::Data)?;
            self.dir.set_receive().map_err(DataDirError::Dir)?;
            self.driving = false;
        }
        self.data.release().map_err(DataDirError::Data)
    }

    fn sample(&mut self) -> Result<LineState, Self::Error> {
        self.data.sample().map_err(DataDirError::Data)
    }
}
```

Why this shape wins:

- **Every platform backend is reused unchanged.** `DataDirLine<EspHalLine, _>`,
  `DataDirLine<EmbassyRpLine, _>`, `DataDirLine<GpiocdevLine, _>` all work
  today, feed the existing `GpioBus`, and inherit all of its fake-time-tested
  framing, break/idle detection, and 7E1/8N1 logic. Zero protocol duplication.
- **The `driving` flag is load-bearing.** `GpioBus` calls `drive()` per bit
  edge during TX; the handoff sequence must run only on the released→driving
  transition, never per bit (re-driving marking mid-byte would corrupt the
  waveform). This is the one bug a naive implementation will have.
- **The matched-level handoff makes both transitions glitch-free** on this
  board: at every step of both sequences, everything touching a shared node is
  driving the same level (marking/low, which is also what the 200k pulldown
  holds). No spurious spacing edge ever reaches the bus — important because a
  spacing glitch after your own stop bit looks like a spurious start bit to a
  listening UART. The orderings that flip DIR first (floating A drives noise
  onto the bus) or float DATA last (host pin fights the translator) each have a
  bad window; this ordering has none.

### Safety-contract encoding: encapsulation, not typestate

The invariant ("DATA high-Z whenever DIR is receive") should be enforced the
way `DataDirLine` above does it — **by owning both pins and exposing no API
that can violate it**. Reject the typestate alternative (`DataDirLine<Driving>`
/ `DataDirLine<Released>`) deliberately:

- The bus layer's drive/release calls are *runtime*-sequenced by protocol state
  (break, mark, TX, turnaround); a compile-time state parameter would have to
  be erased at exactly the layer that matters, buying nothing.
- The existing trait tower (`SemanticLine`, the capability traits, three
  execution models) is uniformly `&mut self`-based; a typestate line couldn't
  implement it without wrappers that reintroduce the runtime flag anyway.

Typestate is the right tool when the *user* sequences operations. Here the user
hands the pins to `DataDirLine::new` and never touches them again; `into_inner`
(provide one) is the documented boundary where the invariant ends. Add a
`#[cfg(test)]`/sim invariant-checking fake (below) to cover the residual risk.

The other half of the safety contract is **construction-time**: the inner line
must be a true high-Z release. `ReleaseMode` is a runtime value, so this can't
be a trait bound without restructuring the platform lines. Pragmatic tiering:
document it on `new()`, have platform convenience constructors (below) always
build the inner line in input-release mode, and let the wire-model test +
bringup evidence catch violations. Do **not** add a marker trait for this —
it would split every platform line type in two for one constructor check.

### Peripheral backends (phase 2)

For the non-bitbang engines, DIR slots into seams that already exist:

- **RP PIO**: the honest endgame is **DIR as a side-set pin** in the TX and
  line-control PIO programs — direction timing then has the same
  `HardwareWaveform` provenance as the data waveform. Cheap interim: toggle a
  GPIO DIR inside `AsyncRpPioRecorderBus::{drive_line, release_line}` next to
  the existing `set_pin_dirs(In/Out)` calls, same matched-level ordering.
- **ESP RMT**: DIR toggles in the existing `prime_released()` /
  `finish_local_tx()` seams (RMT TX already defers physical release to the
  composed inner line — that inner line becomes a `DataDirLine`).
- **UART-TX backends**: caution — a UART TX pin is push-pull whenever muxed, so
  with DIR low it fights the translator's A-side output. Only compose UART TX
  with this PHY on platforms that can detach the pin from the mux on release
  (ESP can; document this as a hard requirement). The STM32
  GPIO-TX/USART-RX-tap composite works as-is: TX is a Flex (wrap in
  `DataDirLine`), and the RX tap on the same node sees local echo while
  driving (drain logic unchanged) and the translator's B→A output while
  released.

Do **not** build a generic `DirGatedBus<B, P>` decorator over arbitrary buses.
It looks appealing (protocol cores do call `drive_line` before writing and
`release_line` after flushing), but it silently depends on that calling
convention, breaks for UART-TX pin-mux reasons anyway, and duplicates what the
per-adapter seams do more honestly. Direction control is PHY-internal; keep it
inside the line/adapter, not wrapped around the bus.

### Provenance and capability matrix

- Release provenance for `DataDirLine`-based buses: report
  `ReleaseProvenance::HighImpedance` — the host pin genuinely floats and the
  bus-side transmitter-off path is the board's 200k pulldown, which is exactly
  the spec's release resistance. Mention the board in the evidence
  `BackendDetail` rather than minting a new enum variant.
- Echo: unchanged (`Suppressed` for `GpioBus`).
- Add a row/footnote to `docs/adapter_capabilities.md`: two-pin lines cannot
  observe the bus during their own transmit → TX-time contention detection
  `NotSupported`.

## 3. Firmware-facing API sketches

Per-platform convenience constructors next to the existing ones, e.g. ESP:

```rust
// sdi12-adapter-esp::esp_hal_gpio
pub fn phy_data_dir_bus<'d>(
    data: impl Pin + 'd,
    dir: impl Pin + 'd,   // configured output-low (receive) FIRST
) -> EspHalPhyBus<'d> {
    let dir = ActiveHighDir(Output::new(dir, Level::Low, OutputConfig::default()));
    let data = EspHalLine::input_release_active_high(
        data, LevelMapping::ACTIVE_HIGH_SPACING, OutputConfig::default());
    GpioBus::new(DataDirLine::new(data, dir).unwrap_infallible(), EspHalDelayTimer::default())
}
```

Constructor rules to bake in everywhere (not leave to app code):

- **Init order: DIR before DATA.** Configure DIR as output-low before touching
  DATA, so there is no window where firmware has claimed the pins but DIR
  floats (the board's 100k pulldown covers reset/boot; firmware should never
  widen that window).
- **`ACTIVE_HIGH_SPACING`, no UART/RMT invert** — the translator is
  non-inverting. This is the #1 foreseeable field bug; the board README already
  shouts it, the constructors should make it unwritable.
- **DATA released: `Pull::None`.** The translator actively drives the host pin
  while released; a pull just wastes µA against it.

## 4. Migration plan (one-pin firmware → adapter-aware)

Nothing above `SemanticLine` changes; the recorder, sensor, sim, and bringup
crates are untouched. Phases, each independently landable:

1. **`DataDirLine` + `DirectionPin` + tests** in `sdi12-adapter-gpio`
   (fake-line unit tests, invariant property test, wire-model test — §5).
2. **Platform constructors + firmware bins**: `phy_data_dir_bus` helpers in
   esp/rp/stm32 adapter crates; clone the existing `recorder-gpio`/`sensor-gpio`
   bins as `recorder-gpio-phy`/`sensor-gpio-phy` taking a DATA and a DIR pin.
3. **Bench**: (a) logic-level smoke, two boards, one through the PHY; (b) the
   real oracle — legacy 5V datalogger and sensor per `docs/hardware.md`
   checklist, evidence through `RecorderHilCase`/`SensorHilCase` including
   measured release timing, source resistance (should read ~1.5k through the
   board), marking/spacing levels, and slew.
4. **Capability matrix + platform_validation.md** updates with measured rows.
5. **Phase 2 (optional, when timing evidence demands it)**: PIO side-set DIR;
   RMT DIR gating in the priming seams.

Existing one-wire harness firmware keeps working unchanged — both regimes are
just different `SemanticLine` values handed to the same `GpioBus`.

## 5. Test strategy

- **Invariant property test** (host, proptest): drive `DataDirLine` over
  recording fakes with arbitrary drive/release/sample sequences; assert the
  trace never contains (DATA output-enabled ∧ DIR receive) except with output
  level = marking, and that the handoff runs exactly once per
  released→driving transition (catches the per-bit-handshake bug).
- **Wire-model test — the highest-value addition.** A ~30-line model of the
  board: `bus = if dir_high { data_out through 1.5k } else { pulldown low }`;
  `host_data_in = if dir_high { data_out } else { bus }`. Run the full
  fake-time `GpioBus` recorder exchange over (a) a plain one-pin fake line and
  (b) `DataDirLine` over the wire model, and **golden-compare the resulting
  bus waveforms**. Identical waveforms is the exact claim "both regimes are
  first-class without duplicating protocol logic," proven mechanically. Also
  assert zero spacing glitches across every turnaround.
- **Reuse the existing `GpioBus` fake-time suite** parameterized over both line
  types (the tests are already line-generic; this is nearly free).
- **Sim**: unchanged — `sdi12-sim` operates at the bus-trait level, above this
  seam, which is precisely why no sim work is needed. (If you want belt and
  braces: an `InvariantLine<L>` debug wrapper usable under any `GpioBus` test.)
- **HIL**: the decisive polarity/threshold oracle remains the real 5V
  datalogger + sensor (board-to-board is self-consistent and can't catch an
  inversion). Evidence fields already cover what matters; add DIR-handoff
  scope captures (zoom on turnarounds) to the bench notes even though they'll
  show nothing — that's the point, and it's cheap proof.

## 6. Pitfalls / spec-compliance risks

1. **Per-bit handoff bug** (§2) — the one real implementation trap.
2. **Turnaround glitches**: any ordering other than matched-level handoff can
   emit a brief spacing pulse right after your stop bit = spurious start bit at
   the listener. The board's slew RC (τ≈5µs) filters sub-µs glitches but is no
   excuse; get the ordering right and verify with the wire-model test.
3. **UART invert misconfiguration** — non-inverting translator, keep
   `ACTIVE_HIGH_SPACING`. Encode in constructors, not docs.
4. **UART-TX pin fight on release** for backends that can't un-mux TX (§2).
5. **TX-time contention blindness** through the LVC1T45 (no B→A path while
   driving). Not a compliance failure — the spec's retry machinery covers
   collisions — but document it and set detection provenance honestly.
6. **Sleep configs**: sensor-side firmware must keep DIR held/pulled low in
   deep sleep (some MCUs freeze pin state in sleep; verify the frozen state is
   receive). The 100k board pulldown covers a *floating* DIR, not a *frozen
   high* DIR.
7. **Release timing budget** (7.5ms): the handoff adds ~3 GPIO writes ≈ µs;
   no risk, but the evidence harness should still capture measured release time
   through the board (the B-side hi-Z transition is the number that matters).
8. **`ReleaseMode::DriveMarking` composed under `DataDirLine`** would drive the
   A side against the translator on every release — the constructor docs and
   platform helpers must make input-release the only reachable configuration.

## 7. Recommendation

**Layer — emphatically not split, and not a richer core trait.**

- The capability-trait tower (`sdi12-bus`) stays the protocol contract.
  Unchanged.
- `SemanticLine { drive, release, sample }` stays the software-PHY contract,
  with the two doc clarifications (§1). One-wire and DATA+DIR are two
  implementations of it; peripheral engines keep their own drive/release seams
  and gain DIR at those seams.
- `DataDirLine` is a *composition* of an existing one-pin line + a
  `DirectionPin`, living in `sdi12-adapter-gpio`. No new crate, no feature
  flags in the core path, every platform backend reused.
- Safety contract: encapsulation + construction rules + property/wire-model
  tests. No typestates, no sealed traits for this (the open trait tower is a
  feature; the invariant lives inside one type, not across the trait boundary).
- Timing/provenance stays **runtime evidence data** (`BusProvenance`,
  bringup evidence), not type-level metadata. The existing provenance system
  already expresses everything this board changes; keep resisting the urge to
  lift it into the type system — the honest boundary is measurement, and the
  evidence harness is where measurement lives.

### Renames/restructuring worth doing before publishing (unrelated to DIR)

- `sdi12-adapter-gpio` undersells itself — it is the generic software PHY
  engine plus the `SemanticLine`/`Timer` contracts that five other crates
  depend on. Either promote `SemanticLine`/`Timer`/`LevelMapping` into
  `sdi12-bus` (they are the de facto second-tier contract) or rename the crate
  (`sdi12-softline`?) so "gpio" doesn't read as "one backend among ten."
  Low urgency; do it in the same breath as any pre-publish rename pass.
- The blocking/`nb`/async trait triplication is the correct embedded-Rust
  price (embedded-hal pays the same); don't fight it with macros or GAT
  gymnastics before 1.0.
- `sdi12-core`'s wire-anomaly overlap with `BusEvent` (`ParityError`,
  `FramingError`, `BusContention`, `Timeout` exist in both) has an implicit
  translation seam; one doc paragraph stating which layer owns which
  representation would prevent a future contributor from "unifying" them.
