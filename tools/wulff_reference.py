"""Reference Wulff shapes from pymatgen for the analysis crate's tests.

Reads `cases.txt` in a directory (a cell name, then h k l energy for each
face family), takes each cell's lattice from `../pymatgen/<name>.cell` and
writes `<name>.ref` with pymatgen's WulffShape measures. Needs pymatgen:

    python -m venv venv && venv/bin/pip install pymatgen
    venv/bin/python -I tools/wulff_reference.py crates/analysis/tests/wulff
"""

import sys
from importlib.metadata import version
from pathlib import Path

from pymatgen.analysis.wulff import WulffShape
from pymatgen.core import Lattice


def read_lattice(path):
    lines = [l for l in path.read_text(encoding="utf-8").splitlines() if not l.startswith("#")]
    assert lines[0] == "lattice"
    return Lattice([[float(x) for x in lines[i].split()] for i in (1, 2, 3)])


def main(directory):
    directory = Path(directory)
    stamp = f"pymatgen {version('pymatgen')}"
    for line in (directory / "cases.txt").read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        name, *numbers = line.split()
        assert len(numbers) % 4 == 0, name
        millers, energies = [], []
        for i in range(0, len(numbers), 4):
            millers.append(tuple(int(x) for x in numbers[i : i + 3]))
            energies.append(float(numbers[i + 3]))
        lattice = read_lattice(directory.parent / "pymatgen" / f"{name}.cell")
        shape = WulffShape(lattice, millers, energies)
        fractions = shape.area_fraction_dict
        out = [
            f"# {stamp}: WulffShape(lattice, millers, energies), default symprec",
            f"volume {float(shape.volume)!r}",
            f"area {float(shape.surface_area)!r}",
            f"weighted_energy {float(shape.weighted_surface_energy)!r}",
            f"shape_factor {float(shape.shape_factor)!r}",
            f"anisotropy {float(shape.anisotropy)!r}",
            f"effective_radius {float(shape.effective_radius)!r}",
            f"vertices {shape.tot_corner_sites}",
        ]
        for miller in millers:
            out.append("family {} {} {} {!r}".format(*miller, float(fractions[miller])))
        (directory / f"{name}.ref").write_text("\n".join(out) + "\n", encoding="utf-8")
        print(name)


if __name__ == "__main__":
    main(sys.argv[1])
