#!/usr/bin/env python3
"""Place the M2 mounting holes (H1-H4) at the board corners after each build.

The holes are declared in the schematic (mechanical.ato) so atopile re-emits
them onto the PCB every build instead of culling them — but atopile stacks every
new footprint at the origin (0,0), nowhere near the board. This drops each hole
at a corner of the board outline, inset INSET_MM from the edges so an M2 standoff
clears the edge and the hole stays inside JLC's hole-to-edge minimum.

Runs as the last step of `just build`. Deterministic and idempotent:
  * Corners are derived from the Edge.Cuts bounding box, so the holes follow the
    board automatically if you resize the outline in KiCad.
  * Re-running with the holes already at their corners writes nothing.
  * Only the four H1-H4 footprints are touched; everything else is left alone.

(Edit it in KiCad and a rebuild would reset the holes to origin then re-place
them here — so change the corner policy in this file, not in the board.)
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

PCB_PATH = Path(__file__).resolve().parent.parent / "layouts" / "default" / "default.kicad_pcb"

INSET_MM = 2.5                      # hole center distance from each board edge
HOLE_REFS = ("H1", "H2", "H3", "H4")  # placed TL, TR, BR, BL respectively


def _fmt(value: float) -> str:
    # KiCad-friendly number: no trailing zeros, integers stay integers.
    return f"{value:g}"


def _edge_cuts_bbox(content: str) -> tuple[float, float, float, float] | None:
    """(min_x, min_y, max_x, max_y) of the board outline on Edge.Cuts.

    Reads gr_rect / gr_line graphics (a rectangular outline or a polyline of
    segments). Each graphic block is checked individually so silk/fab graphics
    that happen to sit nearby never contaminate the box.
    """
    xs: list[float] = []
    ys: list[float] = []

    for graphic in re.finditer(r"\(gr_(?:rect|line)\b.*?\n\t\)", content, re.S):
        block = graphic.group(0)
        if "Edge.Cuts" not in block:
            continue
        for px, py in re.findall(r"\((?:start|end)\s+(-?[\d.]+)\s+(-?[\d.]+)\)", block):
            xs.append(float(px))
            ys.append(float(py))

    if not xs or not ys:
        return None
    return min(xs), min(ys), max(xs), max(ys)


def _corner_targets(bbox: tuple[float, float, float, float]) -> dict[str, tuple[float, float]]:
    min_x, min_y, max_x, max_y = bbox
    return {
        "H1": (min_x + INSET_MM, min_y + INSET_MM),  # top-left
        "H2": (max_x - INSET_MM, min_y + INSET_MM),  # top-right
        "H3": (max_x - INSET_MM, max_y - INSET_MM),  # bottom-right
        "H4": (min_x + INSET_MM, max_y - INSET_MM),  # bottom-left
    }


def _place_hole(content: str, ref: str, x: float, y: float) -> tuple[str, bool]:
    """Rewrite the footprint-level (at ...) of the footprint whose ref is `ref`.

    Footprints are top-level (one-tab) blocks; the placement is the only (at ...)
    at the footprint's own indent (two tabs) — property/pad positions are deeper.
    """
    chunks = re.split(r"(?=\t\(footprint )", content)
    target = f"\t\t(at {_fmt(x)} {_fmt(y)} 0)"
    for index, chunk in enumerate(chunks):
        if re.search(rf'\(property "Reference" "{re.escape(ref)}"', chunk):
            new_chunk, count = re.subn(r"(?m)^\t\t\(at [^\n]*$", target, chunk, count=1)
            if count:
                chunks[index] = new_chunk
                return "".join(chunks), True
            return content, False
    return content, False


def place_mounting_holes(pcb_path: Path) -> tuple[list[str], list[str]]:
    content = pcb_path.read_text()
    bbox = _edge_cuts_bbox(content)
    if bbox is None:
        return [], list(HOLE_REFS)  # no outline -> nothing placed, all "missing"

    targets = _corner_targets(bbox)
    placed: list[str] = []
    missing: list[str] = []
    for ref in HOLE_REFS:
        x, y = targets[ref]
        content, ok = _place_hole(content, ref, x, y)
        (placed if ok else missing).append(ref)

    original = pcb_path.read_text()
    if content != original:
        pcb_path.write_text(content)
    return placed, missing


if __name__ == "__main__":
    pcb = Path(sys.argv[1]) if len(sys.argv) > 1 else PCB_PATH
    if not pcb.exists():
        print(f"No PCB to place holes in ({pcb}); skipping.")
        sys.exit(0)

    placed, missing = place_mounting_holes(pcb)
    print(f"Placed mounting holes at corners: {len(placed)} [{', '.join(placed)}]")
    if missing:
        print(
            f"WARNING: could not place mounting hole(s): {', '.join(missing)} "
            "(missing footprint or no Edge.Cuts outline)",
            file=sys.stderr,
        )
