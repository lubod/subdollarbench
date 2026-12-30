#!/usr/bin/env python3
"""R161 E2: sdb-os careers in points by phase.

    scripts/os-points.py [--runs DIR] <last cell of a career>...

Follows each career back through `chain_from`, takes the best result of every ticket, and
counts it as often as its phase says (`points` in campaigns/sdb-os/campaign.json). The cells'
own records are only read. A career that ended before a phase is counted without it.

R165 V2: under it, how many instructions its last kernel needs for a few things, when
scripts/os-speed.sh has measured them. They do not count.
"""
import argparse
import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent


def career(runs, cell):
    """The cells of a career, the last one first."""
    cells = []
    while cell:
        cells.append(json.loads((runs / cell / "campaign.json").read_text()))
        cell = cells[-1].get("chain_from")
        assert len(cells) < 20, "a chain without an end"
    return cells


def points(spec, cells):
    """(won, most, {ticket: part of it that was won}) over the phases that the career had."""
    tier = {s["id"]: s.get("tier", 1) for s in spec["stages"]}
    best = {}
    for record in (r for c in cells for r in c["stages"]):
        part = (record.get("points") or 0) / tier.get(record["id"], 1)
        best[record["id"]] = max(best.get(record["id"], 0), part)
    phases = [p for p in spec["phases"] if p["id"] <= max(c["phase"] for c in cells)]
    count = {t: p.get("points", 1) for p in phases for t in p["stages"]}
    won = sum(best.get(t, 0) * n for t, n in count.items())
    return round(won, 2), sum(count.values()), best


def speed(runs, cell):
    """The figures of a career's last kernel, one line each; none when nobody measured them."""
    file = runs / "os-speed" / f"{cell}.json"
    if not file.exists():
        return []
    figures = json.loads(file.read_text())
    lines = [f"    {n:>12,}  {what}" if n is not None else f"    {'-':>12}  {what}" for what, n in figures.items()]
    return ["  instructions (does not count):", *lines]


def main():
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("--runs", type=pathlib.Path, default=ROOT / "runs")
    ask.add_argument("--spec", type=pathlib.Path, default=ROOT / "campaigns/sdb-os/campaign.json")
    ask.add_argument("cells", nargs="+")
    args = ask.parse_args()
    spec = json.loads(args.spec.read_text())
    for cell in args.cells:
        cells = career(args.runs, cell)
        won, most, best = points(spec, cells)
        lost = " ".join(f"{t}:{v:g}" for t, v in sorted(best.items()) if v < 1)
        bill = sum(c.get("billed_usd") or 0 for c in cells)
        print(f"{cells[0]['model']} {won:g} of {most:g}, billed ${bill:.2f}, not won in full: {lost or 'none'}")
        for line in speed(args.runs, cell):
            print(line)


if __name__ == "__main__":
    main()
