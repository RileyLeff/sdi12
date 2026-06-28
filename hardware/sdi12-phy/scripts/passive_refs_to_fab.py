#!/usr/bin/env python3
"""Move passive (R, C) reference designators from F.SilkS to F.Fab.

On a small dense board the passive refdes crowd the silkscreen. F.Fab is a
documentation/assembly layer that is NOT printed on the physical board, so
moving the R/C references there declutters the printed silk while keeping the
refdes available in the fab drawing for assembly/rework. The parts you actually
need to orient by at the bench — U (ICs), L (inductor), D (diodes/TVS) and J
(connectors) — keep their silkscreen references.

It runs as a post-step of `just build` (after restore + rename), when the board
is in KiCad-10 form. Like the net-name pass, it runs EVERY build because atopile
regenerates the PCB on each `ato build` and may reset the refdes layer — so this
is deterministic and idempotent, not a one-time edit. (Edit it in KiCad and a
rebuild would revert it; change the policy here instead.)

How it works:
  A footprint's reference is a `(property "Reference" "<ref>" ... (layer "X") ...)`
  block. The layer line is the first `(layer ...)` after the property header. We
  scan line by line: when we see a Reference property whose refdes prefix is in
  HIDE_PREFIXES, we rewrite its next `(layer "F.SilkS")` to `(layer "F.Fab")`.

Safety / behaviour:
  * Scoped to the Reference property block of R/C footprints only — the many
    other `(layer "F.SilkS")` lines (silk graphics, other properties) are
    untouched because we only act between a matching property header and its
    first layer line.
  * Idempotent: a ref already on F.Fab clears tracking with no change, so a
    second run is a no-op.
  * Keep-list is the default: anything not in HIDE_PREFIXES (U, L, D, J, …)
    stays on silk.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

PCB_PATH = Path(__file__).resolve().parent.parent / "layouts" / "default" / "default.kicad_pcb"

# Reference-designator prefixes whose silkscreen label we hide (move to F.Fab).
# Everything else (U, L, D, J, …) keeps its silkscreen reference.
HIDE_PREFIXES: set[str] = {"R", "C"}

_REF_LINE = re.compile(r'\(property "Reference" "([^"]+)"')
_PREFIX = re.compile(r"[A-Za-z]+")


def move_passive_refs_to_fab(pcb_path: Path) -> list[str]:
    lines = pcb_path.read_text().splitlines(keepends=True)
    out: list[str] = []
    pending: str | None = None  # refdes whose layer line we still need to rewrite
    moved: list[str] = []

    for line in lines:
        ref_match = _REF_LINE.search(line)
        if ref_match:
            ref = ref_match.group(1)
            prefix = _PREFIX.match(ref)
            pending = ref if (prefix and prefix.group().upper() in HIDE_PREFIXES) else None
            out.append(line)
            continue

        if pending is not None:
            if '(layer "F.SilkS")' in line:
                line = line.replace('(layer "F.SilkS")', '(layer "F.Fab")')
                moved.append(pending)
                pending = None
            elif "(layer " in line:
                # Reference is already on some other layer (e.g. F.Fab on a
                # second run) — nothing to do; stop tracking this footprint.
                pending = None

        out.append(line)

    if moved:
        pcb_path.write_text("".join(out))
    return moved


if __name__ == "__main__":
    pcb = Path(sys.argv[1]) if len(sys.argv) > 1 else PCB_PATH
    if not pcb.exists():
        # No layout produced (e.g. build failed earlier); nothing to do.
        print(f"No PCB to process ({pcb}); skipping.")
        sys.exit(0)

    moved = move_passive_refs_to_fab(pcb)
    if moved:
        print(f"Moved passive refs to F.Fab: {len(moved)} [{', '.join(sorted(moved))}]")
    else:
        print("Moved passive refs to F.Fab: 0 (already on F.Fab)")
