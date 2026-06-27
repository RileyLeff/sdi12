#!/usr/bin/env python3
"""Rename atopile's auto-generated net names to readable ones.

atopile 0.15.7 names nets after the "strongest" connected pin/rail, which yields
ugly strings like `c_vcca-power-hv`, `c_slew-power-hv`, `hv`, `lv`. This script
rewrites those to human-friendly names in the KiCad PCB.

It runs as the LAST step of `just build` (after restore_kicad10_after_atopile.py),
when the board is in KiCad-10 name-only form: pad nets `(net "X")`, optional
top-level table `(net N "X")`, and zone `(net_name "X")`.

This script is the single source of truth for the readable names. atopile
re-derives its auto names on every `ato build`, so the rename runs every build
to overwrite them — it is deterministic and idempotent, not a one-time seed.
(atopile's `keep_net_names` flag does NOT help here: the KiCad-10 normalize step
strips inline pad names to `(net N)`, leaving nothing for atopile to read back.
To change a net's name, edit the RENAMES map below — not the KiCad file, which a
rebuild would revert.)

Safety / behaviour:
  * Matching is anchored on the FULL quoted net name, so renaming `hv` -> `+5V`
    never corrupts `c_vcca-power-hv` (substring) — only exact `(net "hv")` hits.
  * Idempotent: target names are not keys in the map, so a second run is a no-op.
  * Numbered-only references `(net N)` (segments/vias/zones carry no name there)
    are left untouched — the table entry / pad / net_name carries the rename.
  * Any net name that is neither a known auto-name nor an already-clean name is
    reported as a warning, so heuristic drift is visible instead of silent.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

PCB_PATH = Path(__file__).resolve().parent.parent / "layouts" / "default" / "default.kicad_pcb"

# atopile auto-name -> readable name
RENAMES: dict[str, str] = {
    "lv": "GND",
    "hv": "+5V",
    "c_vcca-power-hv": "VLOGIC",
    "host_data": "MCU_DATA",
    "shift_b": "BUS_DRV",
    "c_slew-power-hv": "SDI12_DATA",
}

# Names that are already good and intentionally left alone (so they don't trip
# the unmapped-name warning). "" is the unconnected net (net 0).
KNOWN_CLEAN: set[str] = {"DIR", "SW", ""} | set(RENAMES.values())

# Matches a named net token in any KiCad form:
#   (net "X")  |  (net 5 "X")  |  (net_name "X")
# Group 1 = prefix up to the opening quote, group 2 = the exact net name,
# group 3 = closing quote + paren.
_NET_TOKEN = re.compile(r'(\(net(?:_name)?\s+(?:\d+\s+)?")((?:[^"\\]|\\.)*)("\))')


def rename_nets(pcb_path: Path) -> tuple[int, dict[str, int], list[str]]:
    content = pcb_path.read_text()
    applied: dict[str, int] = {}
    unmapped: set[str] = set()

    def replace(match: re.Match[str]) -> str:
        name = match.group(2)
        if name in RENAMES:
            applied[name] = applied.get(name, 0) + 1
            return f"{match.group(1)}{RENAMES[name]}{match.group(3)}"
        if name not in KNOWN_CLEAN:
            unmapped.add(name)
        return match.group(0)

    new_content, _ = _NET_TOKEN.subn(replace, content)
    changed = sum(applied.values())
    if changed:
        pcb_path.write_text(new_content)
    return changed, applied, sorted(unmapped)


if __name__ == "__main__":
    pcb = Path(sys.argv[1]) if len(sys.argv) > 1 else PCB_PATH
    if not pcb.exists():
        # No layout produced (e.g. build failed earlier); nothing to rename.
        print(f"No PCB to rename ({pcb}); skipping.")
        sys.exit(0)

    changed, applied, unmapped = rename_nets(pcb)
    if changed:
        detail = ", ".join(f"{k}->{RENAMES[k]} ({n})" for k, n in sorted(applied.items()))
        print(f"Renamed net references: {changed} [{detail}]")
    else:
        print("Renamed net references: 0 (already clean)")

    if unmapped:
        print(
            "WARNING: unrecognized net name(s) left unchanged "
            f"(atopile naming may have drifted): {', '.join(unmapped)}",
            file=sys.stderr,
        )
