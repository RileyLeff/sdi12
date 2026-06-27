# sdi12-phy

A tiny MCU-to-SDI-12 PHY adapter: drop it between any **3v3-logic** (or other
1.65–5.5 V logic) microcontroller and a **legacy 5 V SDI-12 field bus**, and the
protocol talks at compliant levels. Designed for cheap JLCPCB PCBA, hand-solder
/ breadboard friendliness, near-zero idle draw, and field reliability.

> SDI-12 is treated here as a legacy bus we bridge into the modern world. The
> board always produces the 5 V the bus needs; there is no "two 3v3 devices"
> mode.
>
> **Comms-only.** This board level-translates the SDI-12 *data* line and nothing
> else. It does not carry, regulate, or pass through the sensor's field power —
> the 12 V supply belongs on the host/sensor wiring, not here.

## How it works

```
   host MCU (VLOGIC ~3v3)                          SDI-12 field bus (5 V)
   ┌───────────────┐                               ┌──────────────────┐
   │ DATA ◄────────┼──► A   SN74LVC1T45   B ─► 1.5kΩ ──┬─► DATA        │
   │ DIR   ────┬────┼──► DIR  (VCCA=VLOGIC,    │       │               │
   │          100kΩ │    VCCB=5V, non-inv.)    │      200kΩ           │
   │ VLOGIC ───┼────┼─┬───────────────────     │       │   ┌─ TVS 6V  │
   │ GND   ────┴────┼─┼──────────────────────  │       └───┴───┐      │
   └───────────────┘ │                          └── GND ───────┴─ GND │
                     └─► TPS613222A boost ─► 5V                        │
                         (VLOGIC ──L──► SW, self-powered from VOUT)    │
                                                  (12 V never touches this board)
```

(`DATA` is drawn `◄►` because it is bidirectional — see *Firmware implication*.
The `100kΩ` on `DIR` is the fail-safe pulldown.)

**Power.** The board does *not* regulate, carry, or pass through field/12 V
power — that is the host/sensor wiring's job. It rides the host's clean logic
rail (`VLOGIC`) and boosts just that to 5 V (`TPS613222A`, ~6.5 µA Iq, always-on
so the bus line stays defined) for the translator's B side. The `TPS613222A` is
a 3-terminal boost: input enters through `L1` into `SW`, the IC self-powers from
`VOUT` — there is no VIN/EN pin.

**Signal.** `SN74LVC1T45` is a non-inverting, direction-controlled translator.
`A` = host logic (referenced to `VLOGIC`), `B` = 5 V bus side. `DIR` HIGH drives
the bus (A→B); `DIR` LOW releases the bus (B is hi-Z, the 200 kΩ pulldown holds
the line low = marking/idle). Because the part has **no `OE`**, `DIR` is the only
thing deciding direction, so `R3` (100 kΩ) pulls `DIR` low to default the board
to release/listen if the host floats it (reset/boot/unplugged). Because the
translator is **non-inverting**, keep the firmware's
`LevelMapping::ACTIVE_HIGH_SPACING` and do **not** add a UART invert.

**Bus front-end (SDI-12 Appendix A style).**

| Spec requirement | Implementation |
|---|---|
| Transmitter-on source R > 1 kΩ (< 2 kΩ) | `R2` 1.5 kΩ series (the LVC Ron is only ~10–25 Ω, so `R2` carries the requirement on its own — not the ~1 kΩ the old note claimed) |
| Transmitter-off R to GND 160k–360k Ω | `R1` 200 kΩ pulldown |
| Marking low / spacing high (5 V) | translator B driven from boosted 5 V |
| Slew ≤ 1.5 V/µs | `C3` 3.3 nF → ~1 V/µs through `R2` (tune or DNP on the bench) |
| Fail-safe release default | `R3` 100 kΩ `DIR` pulldown |
| Transient protection | `D1` SMAJ6.0CA bidirectional TVS (6 V standoff clears the 5.5 V max spacing, so it doesn't leak on valid highs) |

## Firmware implication

This adapter needs **two** host pins — `DATA` and `DIR` — not the single
`Flex` pin of the `EspHalLine` model. Bind a 2-wire (DATA + DIR) line backend:
drive `DIR` high while transmitting, low to release/listen.

`DATA` is a **bidirectional** pin, not just an output. Because the `SN74LVC1T45`
has no `OE`, when `DIR` is low the translator actively drives the host-side
`DATA` pin from the bus (B→A). Firmware **must** set the host `DATA` GPIO to
input / hi-Z whenever `DIR` is low, or the GPIO will fight the translator. The
`R3` pulldown only sets the power-on default (release); firmware still owns the
DATA-pin direction during operation.

## Connectors

| Conn | Designator | Footprint (2.54 mm THT) | Pinout |
|---|---|---|---|
| MCU | `J2` | 4-pos | `GND` · `VLOGIC` · `DATA` · `DIR` |
| bus | `J1` | 2-pos | `DATA` · `GND` |

Both interfaces are **2.54 mm-pitch through-hole** footprints with
**breadboard/header-compatible holes**, and both ship **unpopulated** by default.
The same holes accept, by assembly choice:

- a **0.1″ male header** → breadboard, socket onto a carrier, or solder a module
  daughterboard down;
- a **2.54 mm screw terminal** (rated up to **18 AWG**) → tool-free field wiring,
  no soldering iron needed (just a small screwdriver);
- **direct wires**.

The footprint *envelope* is the screw terminal (the larger of the two), so a
header always fits inside it. The default SKU is a **bare module** — populate
whatever connector the install wants, or mark them DNP at JLC assembly (note:
atopile 0.15.7 has no source-level DNP, so the footprints always exist on the
board; "unpopulated" is the assembly-order default). The bus side carries only
the two **data** conductors (`DATA` + `GND`) — the sensor's field power never
comes near this board.

## BOM (≈ $0.50 in parts)

| Ref | Value | MPN | LCSC |
|---|---|---|---|
| U1 | 5 V boost | TPS613222ADBVR | C2071163 |
| U2 | level translator | SN74LVC1T45DBVR | C7843 |
| L1 | 2.2 µH / 3 A / 55 mΩ | FTC252012S2R2MBCA | C5832372 |
| C1 | 10 µF 25 V 0805 | CL21A106KAYNNNE | C15850 |
| C2 | 22 µF 25 V 0805 | CL21A226MAQNNNE | C45783 |
| C4, C5 | 100 nF 0603 | CC0603KRX7R9BB104 | C14663 |
| C3 | 3.3 nF 0603 (slew) | CL10B332KB8NNNC | C1613 |
| R2 | 1.5 kΩ 1 % 0603 (source) | 0603WAF1501T5E | C22843 |
| R1 | 200 kΩ 1 % 0603 (pulldown) | 0603WAF2003T5E | C25811 |
| R3 | 100 kΩ 1 % 0603 (DIR fail-safe) | 0603WAF1003T5E | C25803 |
| D1 | SMAJ6.0CA (data TVS, 6 V standoff) | SMAJ6.0CA | C78403 |
| J2 | 4-pos 2.54 mm terminal/header (MCU) — *optional* | DB125-2.54-4P-GN-S | C918122 |
| J1 | 2-pos 2.54 mm terminal/header (bus) — *optional* | DB125-2.54-2P-GN-S | C918120 |

The data TVS (`D1`) is now an **extended** part — the SMAJ**6.0**CA standoff we
need to clear the 5.5 V max spacing level isn't on JLC's no-fee shelf, so it
carries a one-time feeder fee (the SMAJ5.0CA was no-fee but leaked at the
operating voltage). `J1`/`J2` are optional (default-unpopulated) — populate a
screw terminal *or* a 0.1″ header; both are extended parts, but the feeder fee
only applies if you actually assemble them. Most passives are basic.

## Net names

atopile auto-derives net names from the strongest connected pin/rail, which
yields ugly strings (`c_vcca-power-hv`, `c_slew-power-hv`, `hv`, `lv`, …). The
`just build` pipeline rewrites them to readable names as its last step
(`scripts/rename_nets.py`), so the board you open in KiCad shows:

| Net | Meaning | (was) |
|---|---|---|
| `+5V` | boosted 5 V rail — VOUT / VCCB | `hv` |
| `GND` | common ground | `lv` |
| `VLOGIC` | host logic rail — 3v3 input / VCCA | `c_vcca-power-hv` |
| `MCU_DATA` | host data line — J2 ↔ translator A | `host_data` |
| `BUS_DRV` | translator B output, pre-1.5 kΩ series R | `shift_b` |
| `SDI12_DATA` | the SDI-12 bus node — J1 | `c_slew-power-hv` |
| `DIR` | direction control | *(already clean)* |
| `SW` | boost switch node — L1 ↔ U1 | *(already clean)* |

**To rename a net, edit the `RENAMES` map in `scripts/rename_nets.py`** — not the
KiCad file. atopile re-derives its auto names on every `ato build`, so the rename
runs every build (deterministic, idempotent); a name typed into KiCad would be
reverted on the next build. (atopile's `keep_net_names` flag can't preserve
KiCad-side names here because the KiCad-10 normalize step strips inline pad names
before atopile reads them.) Renaming never affects connectivity.

## Build

Use **`just build`**, not bare `ato build`:

```
just build      # normalize KiCad-10 -> ato build -> restore KiCad-10 -> prettify net names
```

Open **`layouts/default/default.kicad_pcb`** in KiCad to do the layout (it's a
bare `.kicad_pcb` — there's no `.kicad_pro`; open it in the standalone PCB Editor
and let KiCad create the project file when it offers).

> **Why `just build`?** atopile 0.15.7's PCB parser predates KiCad 10's board
> format. Once KiCad 10 touches the `.kicad_pcb` (kicad-cli during a build, or
> you saving in the GUI) it writes the `(tenting (front yes) …)` via-protection
> setup block, which atopile then refuses to *reload* — so every build after the
> first dies in "Loading PCB". `just build` sandwiches `ato build` between a
> down-convert that collapses that block so atopile can read it
> (`scripts/normalize_kicad10_for_atopile.py`) and a restore that expands it back
> for KiCad (`scripts/restore_kicad10_after_atopile.py`), then prettifies the net
> names (`scripts/rename_nets.py`). Placement/routing is preserved.
> (`just normalize` / `just restore` / `just rename` run the steps individually.)
>
> The restore step deliberately **keeps atopile's `(net N "name")` declaration
> table intact** — KiCad builds its net list from that table, so an earlier
> version that stripped it left every net showing as a bare code number (`1`,
> `2`, …) in the PCB editor. The proper long-term fix is aligning versions —
> KiCad 9 for layout, or an atopile that speaks KiCad 10.

## Layout & open items (for the KiCad pass)

- **Board outline:** a placeholder 30 × 20 mm `Edge.Cuts` rectangle is in the
  layout — resize it to taste once you've placed the parts. The footprints land
  in atopile's default auto-scatter; drag them inside the outline (connectors on
  opposite edges: `J2` MCU terminal one end, `J1` bus terminal the other).
- **Connector hole size:** the 2.54 mm terminal footprint sets the hole/courtyard
  envelope so a screw terminal *or* a 0.1″ header fits the same pads — keep that
  envelope clear even if you expect headers.
- **Boost loop:** keep `L1`, `C2` (`VOUT`), and `U1` GND tight; short `SW` node.
- **Decoupling:** `C4` at U2 VCCA pin, `C5`/`C2` at U2 VCCB pin, `C1` at the
  inductor input.
- **Bus protection placement:** `D1`, `R2`, `R1`, `C3` close to the `J1` screw
  terminal; let the clamp see the connector first.
- **5 V hosts:** add a solder-jumper option to bypass the boost (short `VLOGIC`
  → 5 V rail) so a 5 V MCU can skip the boost entirely.
- **Slew (`C3`):** validate on the scope; raise/lower or DNP to keep
  ≤ 1.5 V/µs across the cable lengths you care about.

## Validation

Bench-validate the physical layer against the checklist in
[`../../docs/hardware.md`](../../docs/hardware.md) (marking/spacing voltages,
source/release resistance, slew, break/byte timing) and feed measurements into
the `RecorderHilCase` / `SensorHilCase` evidence harness. A real 5 V datalogger
+ sensor is the only true oracle for polarity/threshold correctness — board-to-
board can't catch those because both ends are self-consistent.
