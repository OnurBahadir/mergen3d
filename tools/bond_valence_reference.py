"""Reference bond-valence sums and oxidation states from pymatgen.

Reads the `*.cell` files a directory's `cells.txt` lists (lattice rows, then one atom per
line: symbol, occupancy, fractional x y z, B) and writes `<name>.bv.ref` next
to it. Atoms at one position become one pymatgen site with their
composition. For each atom the file gives its group of equivalent sites (the
first atom of the group's first site), the bond-valence sum of its site as
BVAnalyzer computes it, and the oxidation state BVAnalyzer assigns to its
element there, or the error BVAnalyzer raised. Needs pymatgen:

    python -m venv venv && venv/bin/pip install pymatgen
    venv/bin/python -I tools/bond_valence_reference.py crates/analysis/tests/bond_valence
"""

import sys
from importlib.metadata import version
from pathlib import Path

from pymatgen.core import Lattice, Structure
from pymatgen.core.bond_valence import (
    BVAnalyzer,
    calculate_bv_sum,
    calculate_bv_sum_unordered,
    get_z_ordered_elmap,
)
from pymatgen.symmetry.analyzer import SpacegroupAnalyzer

SYMM_TOL = 0.1
MAX_RADIUS = 4
SCALE = 1.0


def read_cell(path):
    lines = [l for l in path.read_text(encoding="utf-8").splitlines() if not l.startswith("#")]
    assert lines[0] == "lattice"
    matrix = [[float(x) for x in lines[i].split()] for i in (1, 2, 3)]
    count = int(lines[4].split()[1])
    sites, site_of_atom, atom_symbols = [], [], []
    index = {}
    for line in lines[5 : 5 + count]:
        symbol, occupancy, x, y, z, _ = line.split()
        f = [float(x), float(y), float(z)]
        key = tuple(round((v - int(v // 1)) * 1e6) % 1_000_000 for v in f)
        if key not in index:
            index[key] = len(sites)
            sites.append((f, {}))
        species = sites[index[key]][1]
        species[symbol] = species.get(symbol, 0.0) + float(occupancy)
        site_of_atom.append(index[key])
        atom_symbols.append(symbol)
    structure = Structure(Lattice(matrix), [s for _, s in sites], [f for f, _ in sites])
    return structure, site_of_atom, atom_symbols


def main(directory):
    directory = Path(directory)
    stamp = f"pymatgen {version('pymatgen')}"
    names = (directory / "cells.txt").read_text(encoding="utf-8").split()
    for cell in (directory / f"{name}.cell" for name in names):
        structure, site_of_atom, symbols = read_cell(cell)
        first_atom = {}
        for atom, site in enumerate(site_of_atom):
            first_atom.setdefault(site, atom)
        groups = SpacegroupAnalyzer(structure, SYMM_TOL).get_symmetrized_structure().equivalent_indices
        group_of_site = {}
        for indices in groups:
            for site in indices:
                group_of_site[site] = first_atom[indices[0]]
        sums = []
        for site in structure:
            neighbours = structure.get_neighbors(site, MAX_RADIUS)
            if structure.is_ordered:
                sums.append(calculate_bv_sum(site, neighbours, SCALE))
            else:
                sums.append(calculate_bv_sum_unordered(site, neighbours, SCALE))
        analyzer = BVAnalyzer(symm_tol=SYMM_TOL, max_radius=MAX_RADIUS, distance_scale_factor=SCALE)
        try:
            valences = analyzer.get_valences(structure)
            error = None
        except ValueError as e:
            valences = None
            error = str(e).replace("\n", " ")
        out = [
            f"# {stamp}: BVAnalyzer(symm_tol={SYMM_TOL}, max_radius={MAX_RADIUS}, "
            f"distance_scale_factor={SCALE}).get_valences",
            "# columns: group sum state (per atom of the cell file)",
        ]
        if error is not None:
            out.append(f"error {error}")
        for atom, site in enumerate(site_of_atom):
            if valences is None:
                state = "-"
            elif structure.is_ordered:
                state = str(valences[site])
            else:
                order = [sp.symbol for sp, _ in get_z_ordered_elmap(structure[site].species)]
                state = str(valences[site][order.index(symbols[atom])])
            out.append(f"{group_of_site[site]} {sums[site]:.10f} {state}")
        (directory / f"{cell.stem}.bv.ref").write_bytes(("\n".join(out) + "\n").encode("utf-8"))
        print(cell.stem, "error" if error else "ok")


if __name__ == "__main__":
    main(sys.argv[1])
