#!/usr/bin/env python3
"""Restore KiCad 10 PCB syntax after Atopile 0.15.x updates the board.

This is the inverse of normalize_kicad10_for_atopile.py and the key to
preserving manual layout (ground pour, vias, routing) across `ato build`.

Two jobs:

1. Expand the collapsed via-protection / tenting setup block back to the
   KiCad-10 long form (atopile can only read the collapsed form).

2. Convert ALL net references back to NAME-ONLY form and drop the top-level
   `(net N "name")` declaration table:
       (net 9 "GND")  ->  (net "GND")     # pads (inline-named, numbered)
       (net 9)        ->  (net "GND")     # vias / tracks / zones (number-only)
   and remove the `^\t(net N "name")` table entirely.

   WHY name-only is the whole point: atopile renumbers nets every build. If the
   committed PCB stores net *numbers* (as KiCad natively does), then manually
   placed copper — the GND pour, stitching vias, hand-routed tracks — freezes
   the number it was drawn with while atopile's table drifts, silently orphaning
   that copper onto a stale net. Anchoring every reference to the net *name*
   makes the numbers ephemeral: normalize re-derives fresh numbers from names on
   the way in, restore collapses back to names on the way out, so nothing
   desyncs. (This mirrors the saptest1 pipeline.)

   The earlier "every net shows as a bare 1/2/3 in the PCB editor" bug was the
   opposite mistake: the table was removed but numbered refs were left behind,
   so KiCad had codes it could no longer name. Converting EVERY numbered ref to
   name-only — pads included — is what avoids that.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

PCB_PATH = Path(__file__).resolve().parent.parent / "layouts" / "default" / "default.kicad_pcb"
UUID_LOOKAHEAD_LINES = 12
NET_NAME_LOOKAHEAD_LINES = 4


def _decode_net(raw_name: str) -> str:
    return bytes(raw_name, "utf-8").decode("unicode_escape")


def _quote_net(name: str) -> str:
    return '"' + name.replace("\\", "\\\\").replace('"', '\\"') + '"'


def _read_net_table(content: str) -> dict[int, str]:
    nets: dict[int, str] = {0: ""}
    for match in re.finditer(r'^\t\(net\s+(\d+)\s+"((?:[^"\\]|\\.)*)"\)\n?', content, re.M):
        nets[int(match.group(1))] = _decode_net(match.group(2))
    return nets


def _nearby_uuid(lines: list[str], line_index: int) -> str | None:
    stop = min(len(lines), line_index + UUID_LOOKAHEAD_LINES)
    for index in range(line_index, stop):
        match = re.search(r'\(uuid\s+"([^"]+)"\)', lines[index])
        if match:
            return match.group(1)
    return None


def _nearby_net_name(lines: list[str], line_index: int) -> str | None:
    stop = min(len(lines), line_index + NET_NAME_LOOKAHEAD_LINES)
    for index in range(line_index, stop):
        match = re.search(r'\(net_name\s+"((?:[^"\\]|\\.)*)"\)', lines[index])
        if match:
            return _decode_net(match.group(1))
    return None


def _read_uuid_net_references(content: str) -> dict[str, str]:
    """Map each object's UUID to its net name, read from the *prior* PCB snapshot.

    This is how manually-placed copper (vias, hand-routed tracks) survives the
    desync: atopile renumbers nets every build and carries preserved copper's net
    *number* through verbatim, so that number no longer indexes the regenerated
    table. The UUID, however, is stable across builds — so we look the net name up
    by UUID from the snapshot taken before this build.

    The snapshot may be in either form, so all three are handled:
      * name-only        `(net "GND")`            -> the inline name
      * numbered+name    `(net 3 "GND")`          -> the inline name (KiCad pads)
      * number-only      `(net 3)` + a `(net N "GND")` table  -> via the table
    A board freshly produced by our build is name-only; one re-saved by the KiCad
    editor is native numbered+table. Both resolve.
    """
    table = _read_net_table(content)
    references: dict[str, str] = {}
    lines = content.splitlines()
    for index, line in enumerate(lines):
        # Skip the top-level net declaration table (single-tab indent) so its
        # entries don't get bound to some unrelated nearby footprint UUID.
        if re.match(r'\t\(net\s+\d+\s+"', line):
            continue

        name: str | None = None
        named = re.search(r'\(net\s+\d+\s+"((?:[^"\\]|\\.)*)"\)', line)
        if named:
            name = _decode_net(named.group(1))
        else:
            name_only = re.search(r'\(net\s+"((?:[^"\\]|\\.)*)"\)', line)
            if name_only:
                name = _decode_net(name_only.group(1))
            else:
                number_only = re.search(r'\(net\s+(\d+)\)', line)
                if number_only and int(number_only.group(1)) in table:
                    name = table[int(number_only.group(1))]

        if name is None:
            continue
        uuid = _nearby_uuid(lines, index)
        if uuid:
            references[uuid] = name
    return references


def _read_git_reference(revision: str) -> str:
    result = subprocess.run(
        ["git", "show", revision],
        check=True,
        capture_output=True,
        text=True,
    )
    return result.stdout


def _restore_via_protection_setup(content: str) -> tuple[str, int]:
    pattern = re.compile(r'(?P<indent>\t+)\(tenting(?P<layers>(?:\s+(?:front|back))*)\)')

    def replacement(match: re.Match[str]) -> str:
        layers = set(match.group("layers").split())
        indent = match.group("indent")
        front = "yes" if "front" in layers else "no"
        back = "yes" if "back" in layers else "no"
        return (
            f"{indent}(tenting\n"
            f"{indent}\t(front {front})\n"
            f"{indent}\t(back {back})\n"
            f"{indent})\n"
            f"{indent}(covering\n"
            f"{indent}\t(front no)\n"
            f"{indent}\t(back no)\n"
            f"{indent})\n"
            f"{indent}(plugging\n"
            f"{indent}\t(front no)\n"
            f"{indent}\t(back no)\n"
            f"{indent})\n"
            f"{indent}(capping no)\n"
            f"{indent}(filling no)"
        )

    return pattern.subn(replacement, content)


def _remove_net_table(content: str) -> tuple[str, int]:
    return re.subn(r'^\t\(net\s+\d+\s+"(?:[^"\\]|\\.)*"\)\n?', "", content, flags=re.M)


def _restore_name_only_net_references(
    content: str,
    nets: dict[int, str],
    uuid_net_references: dict[str, str] | None = None,
) -> tuple[str, int]:
    """Convert number-only refs `(net N)` (vias / tracks / zones) to `(net "name")`."""
    uuid_net_references = uuid_net_references or {}
    unresolved: list[str] = []
    replacements = 0
    restored_lines: list[str] = []
    lines = content.splitlines(keepends=True)

    for index, line in enumerate(lines):
        def replacement(match: re.Match[str]) -> str:
            net_id = int(match.group(1))
            if net_id in nets:
                return f"(net {_quote_net(nets[net_id])})"

            net_name = _nearby_net_name(lines, index)
            if net_name is not None:
                return f"(net {_quote_net(net_name)})"

            uuid = _nearby_uuid(lines, index)
            if uuid and uuid in uuid_net_references:
                return f"(net {_quote_net(uuid_net_references[uuid])})"

            unresolved.append(f"line {index + 1}: net {net_id}, uuid {uuid or 'unknown'}")
            return match.group(0)

        updated, count = re.subn(r'\(net\s+(\d+)\)', replacement, line)
        replacements += count
        restored_lines.append(updated)

    if unresolved:
        details = "\n".join(unresolved[:25])
        extra = "" if len(unresolved) <= 25 else f"\n... and {len(unresolved) - 25} more"
        raise RuntimeError(f"Could not resolve all numbered net references:\n{details}{extra}")

    return "".join(restored_lines), replacements


def _restore_named_pad_references(content: str) -> tuple[str, int]:
    """Strip the number from inline-named refs: `(net N "GND")` -> `(net "GND")`.

    Run AFTER _remove_net_table so this only touches pad references (the table
    entries are already gone). The name is carried inline, so no lookup needed.
    """
    return re.subn(r'\(net\s+\d+\s+("(?:[^"\\]|\\.)*")\)', r"(net \1)", content)


def restore_pcb(pcb_path: Path, reference_content: str | None = None) -> tuple[int, int, int]:
    content = pcb_path.read_text()
    nets = _read_net_table(content)
    uuid_net_references = _read_uuid_net_references(reference_content) if reference_content else {}

    content, via_setup_changes = _restore_via_protection_setup(content)
    # number-only refs first (need the table, which is still present)
    content, numbered_changes = _restore_name_only_net_references(content, nets, uuid_net_references)
    # then drop the table, then collapse the inline-named pad refs
    content, net_table_removals = _remove_net_table(content)
    content, pad_changes = _restore_named_pad_references(content)

    net_reference_changes = numbered_changes + pad_changes
    if via_setup_changes or net_table_removals or net_reference_changes:
        pcb_path.write_text(content)

    return via_setup_changes, net_table_removals, net_reference_changes


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("pcb", nargs="?", type=Path, default=PCB_PATH)
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--reference-git")
    args = parser.parse_args()

    pcb = args.pcb
    if not pcb.exists():
        # ato build did not produce a layout (e.g. build failed earlier); nothing
        # to restore. Don't mask that with our own error.
        print(f"No PCB to restore ({pcb}); skipping.")
        sys.exit(0)

    reference_content = None
    if args.reference:
        if args.reference.exists():
            reference_content = args.reference.read_text()
        else:
            # First build (no prior snapshot) or a prior build failed before one
            # was written. Fall back to table / net_name resolution only; if some
            # manual copper can't be resolved that way, restore will say so.
            print(f"(reference {args.reference} not found; using table/net_name only)")
    elif args.reference_git:
        reference_content = _read_git_reference(args.reference_git)

    via_setup_changes, net_table_removals, net_reference_changes = restore_pcb(pcb, reference_content)
    print(
        "Restored KiCad 10 syntax after Atopile: "
        f"{via_setup_changes} via setup block(s), "
        f"{net_table_removals} net table entry/entries, "
        f"{net_reference_changes} name-only net reference(s)"
    )
