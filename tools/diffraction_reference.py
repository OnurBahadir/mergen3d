"""Reference powder patterns from pymatgen for the analysis crate's tests.

Reads every `*.cell` file in a directory (lattice rows, then one atom per
line: symbol, occupancy, fractional x y z, B in square angstroms) and writes
`<name>.<calc>.ref` next to it with pymatgen's peaks. Needs pymatgen:

    python -m venv venv && venv/bin/pip install pymatgen
    venv/bin/python -I tools/diffraction_reference.py crates/analysis/tests/pymatgen
"""

import sys
from importlib.metadata import version
from pathlib import Path

from pymatgen.analysis.diffraction.neutron import NDCalculator
from pymatgen.analysis.diffraction.xrd import XRDCalculator
from pymatgen.core import Lattice, Structure

# name: (probe, wavelength, two-theta range); "mo" only for a few cells.
CALCULATIONS = {
    "cu": ("xray", 1.54056, (0, 90)),
    "neutron": ("neutron", 1.54, (10, 120)),
    "mo": ("xray", 0.70930, (5, 60)),
}
WITH_MO = {"si", "rutile", "nacl-thermal", "cod-9007286", "cod-4335639"}


def read_cell(path):
    lines = [l for l in path.read_text(encoding="utf-8").splitlines() if not l.startswith("#")]
    assert lines[0] == "lattice"
    matrix = [[float(x) for x in lines[i].split()] for i in (1, 2, 3)]
    count = int(lines[4].split()[1])
    species, coords, b_factors = [], [], {}
    for line in lines[5 : 5 + count]:
        symbol, occupancy, x, y, z, b = line.split()
        species.append({symbol: float(occupancy)})
        coords.append([float(x), float(y), float(z)])
        if b_factors.setdefault(symbol, float(b)) != float(b):
            raise ValueError(f"{path.name}: {symbol} has more than one B; pymatgen takes one per element")
    return Structure(Lattice(matrix), species, coords), {k: v for k, v in b_factors.items() if v > 0}


def main(directory):
    directory = Path(directory)
    stamp = f"pymatgen {version('pymatgen')}"
    for cell in sorted(directory.glob("*.cell")):
        structure, b_factors = read_cell(cell)
        for calc, (probe, wavelength, two_theta) in CALCULATIONS.items():
            if calc == "mo" and cell.stem not in WITH_MO:
                continue
            kind = XRDCalculator if probe == "xray" else NDCalculator
            calculator = kind(wavelength=wavelength, debye_waller_factors=b_factors or None)
            pattern = calculator.get_pattern(structure, two_theta_range=two_theta)
            out = [
                f"# {stamp}: {kind.__name__}(wavelength={wavelength}, debye_waller_factors={b_factors})",
                f"# get_pattern(two_theta_range={two_theta}); columns: two_theta intensity d",
                f"probe {probe}",
                f"wavelength {wavelength}",
                f"range {two_theta[0]} {two_theta[1]}",
                f"thermal {1 if b_factors else 0}",
            ]
            for x, y, d in zip(pattern.x, pattern.y, pattern.d_hkls):
                out.append(f"{x:.8f} {y:.8f} {d:.8f}")
            (directory / f"{cell.stem}.{calc}.ref").write_bytes(("\n".join(out) + "\n").encode("utf-8"))
        print(cell.stem)


if __name__ == "__main__":
    main(sys.argv[1])
