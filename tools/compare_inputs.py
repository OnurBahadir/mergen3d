"""Compares how MERGEN3D reads and writes input files with ASE, and the
cells of pw.x's Bravais lattices, which ASE does not know, with the table in
its documentation.

    python -I tools/compare_inputs.py make FOLDER
        writes samples: every Bravais lattice of pw.x in both notations, and
        the units and layouts CASTEP and FHI-aims know
    MERGEN3D_DFT=FOLDER MERGEN3D_DUMP=dump.json \\
        cargo test -p mergen3d-io --test calculation -- --ignored dump_inputs
    python -I tools/compare_inputs.py check dump.json

`check` reads each file with ASE as well, and with ASE the files MERGEN3D
wrote from it: one in the same format with the rest kept, and a new one in
every input format.
"""

import io
import json
import os
import re
import sys
import warnings

import numpy as np

warnings.filterwarnings("ignore")
BOHR = 0.529177210903

LATTICES = {
    1: {}, 2: {}, 3: {}, -3: {}, 4: {"c": 1.6}, 5: {"ab": 0.3}, -5: {"ab": 0.3}, 6: {"c": 1.4},
    7: {"c": 1.4}, 8: {"b": 1.2, "c": 1.5}, 9: {"b": 1.2, "c": 1.5}, -9: {"b": 1.2, "c": 1.5},
    91: {"b": 1.2, "c": 1.5}, 10: {"b": 1.2, "c": 1.5}, 11: {"b": 1.2, "c": 1.5},
    12: {"b": 1.2, "c": 1.5, "ab": 0.2}, -12: {"b": 1.2, "c": 1.5, "ac": 0.2},
    13: {"b": 1.2, "c": 1.5, "ab": 0.2}, -13: {"b": 1.2, "c": 1.5, "ac": 0.2},
    14: {"b": 1.2, "c": 1.5, "bc": 0.1, "ac": 0.2, "ab": 0.3},
}


def make(folder):
    os.makedirs(folder, exist_ok=True)

    def write(name, text):
        with open(os.path.join(folder, name), "w", encoding="utf-8") as file:
            file.write(text)

    for ibrav, shape in LATTICES.items():
        ratios = f"celldm(1) = {5.0 / BOHR:.12f}"
        names = "A = 5.0"
        for key, place, name in (("b", 2, "B"), ("c", 3, "C")):
            if key in shape:
                ratios += f", celldm({place}) = {shape[key]}"
                names += f", {name} = {5.0 * shape[key]}"
        slots = {"bc": 4, "ac": 5, "ab": 6} if ibrav == 14 else {"ab": 4, "ac": 5}
        for key, place in slots.items():
            if key in shape:
                ratios += f", celldm({place}) = {shape[key]}"
                names += f", cos{key.upper()} = {shape[key]}"
        for notation, text in (("celldm", ratios), ("abc", names)):
            write(f"ibrav{ibrav}_{notation}.in", f"""! a comment with = and 'quotes'
&CONTROL
  calculation = 'scf' ! nat = 99
  title = 'ibrav {ibrav}, a/b = c'
/
&system
  ibrav={ibrav}, {text}
  nat = 2, ntyp = 2, ecutwfc = 30.0 ecutrho = 120.0
/
&ELECTRONS
  conv_thr = 1.0d-8
/
ATOMIC_SPECIES
Na1 22.99 Na.UPF
Cl 35.45 Cl.UPF
K_POINTS automatic
 4 4 4 0 0 0
ATOMIC_POSITIONS crystal
Na1 0.0 0.0 0.0 0 0 1
Cl 0.5 0.25 0.1
""")
    cell = "3.1 0.1 0.0\n0.0 4.2 0.3\n0.2 0.0 5.3\n"
    for unit, positions in (("alat", "alat"), ("bohr", "bohr"), ("angstrom", "angstrom")):
        write(f"free_{unit}.in", f"""&CONTROL
/
&SYSTEM
  ibrav = 0
  {'celldm(1) = 2.0' if unit == 'alat' else ''}
  nat = 2
  ntyp = 1
  ecutwfc = 20
/
&ELECTRONS
/
CELL_PARAMETERS {{{unit}}}
{cell}
ATOMIC_SPECIES
 C 12.0 C.UPF
ATOMIC_POSITIONS ({positions})
 C 0.0 0.0 0.0
 C 1.1 1.2 1.3
K_POINTS gamma
""")
    write("abc.cell", """%BLOCK LATTICE_ABC
ang
 4.0 5.0 6.0
 80 95 110
%ENDBLOCK LATTICE_ABC
%block positions_frac
 Fe 0.0 0.0 0.0 SPIN= 2.0
 Fe:1 0.5 0.5 0.5 SPIN=-2.0
 O 0.1 0.2 0.3
%endblock positions_frac
KPOINT_MP_GRID 3 3 3
%BLOCK IONIC_CONSTRAINTS
 1 Fe 1 1 0 0
 2 O 1 0 0 1
%ENDBLOCK IONIC_CONSTRAINTS
""")
    write("abs.cell", """%BLOCK LATTICE_CART
bohr
 8.0 0.0 0.0
 0.0 9.0 0.0
 1.0 0.0 10.0
%ENDBLOCK LATTICE_CART
%BLOCK POSITIONS_ABS
bohr
 H 0.0 0.0 0.0
 H 1.4 0.0 0.0
%ENDBLOCK POSITIONS_ABS
SYMMETRY_GENERATE
""")
    write("water.geometry.in", """# water
atom 0.0 0.0 0.0 O
  initial_charge 0.5
atom 0.96 0.0 0.0 H
  initial_moment 0.5
  constrain_relaxation .true.
atom -0.24 0.93 0.0 H
  constrain_relaxation x
""")
    write("slab.geometry.in", """lattice_vector 3.0 0.0 0.0
  constrain_relaxation .true.
lattice_vector 1.5 2.6 0.0
lattice_vector 0.0 0.0 20.0
atom_frac 0.0 0.0 0.0 Cu
atom_frac 0.3333333333 0.3333333333 0.11 Cu
""")


def documented(ibrav, a, b, c, bc, ac, ab):
    """The cell vectors as https://www.quantum-espresso.org/Doc/INPUT_PW.html
    gives them for each `ibrav`."""
    root = np.sqrt
    sin_ab, sin_ac = root(1 - ab**2), root(1 - ac**2)
    tx, ty, tz = (root(x) for x in ((1 - ab) / 2, (1 - ab) / 6, (1 + 2 * ab) / 3))
    u, v = tz - 2 * root(2) * ty, tz + root(2) * ty
    high = root(max(0, 1 + 2 * bc * ac * ab - bc**2 - ac**2 - ab**2))
    return np.array({
        1: [[a, 0, 0], [0, a, 0], [0, 0, a]],
        2: a / 2 * np.array([[-1, 0, 1], [0, 1, 1], [-1, 1, 0]]),
        3: a / 2 * np.array([[1, 1, 1], [-1, 1, 1], [-1, -1, 1]]),
        -3: a / 2 * np.array([[-1, 1, 1], [1, -1, 1], [1, 1, -1]]),
        4: [[a, 0, 0], [-a / 2, a * root(3) / 2, 0], [0, 0, c]],
        5: a * np.array([[tx, -ty, tz], [0, 2 * ty, tz], [-tx, -ty, tz]]),
        -5: a / root(3) * np.array([[u, v, v], [v, u, v], [v, v, u]]),
        6: [[a, 0, 0], [0, a, 0], [0, 0, c]],
        7: a / 2 * np.array([[1, -1, c / a], [1, 1, c / a], [-1, -1, c / a]]),
        8: [[a, 0, 0], [0, b, 0], [0, 0, c]],
        9: [[a / 2, b / 2, 0], [-a / 2, b / 2, 0], [0, 0, c]],
        -9: [[a / 2, -b / 2, 0], [a / 2, b / 2, 0], [0, 0, c]],
        91: [[a, 0, 0], [0, b / 2, -c / 2], [0, b / 2, c / 2]],
        10: [[a / 2, 0, c / 2], [a / 2, b / 2, 0], [0, b / 2, c / 2]],
        11: [[a / 2, b / 2, c / 2], [-a / 2, b / 2, c / 2], [-a / 2, -b / 2, c / 2]],
        12: [[a, 0, 0], [b * ab, b * sin_ab, 0], [0, 0, c]],
        -12: [[a, 0, 0], [0, b, 0], [c * ac, 0, c * sin_ac]],
        13: [[a / 2, 0, -c / 2], [b * ab, b * sin_ab, 0], [a / 2, 0, c / 2]],
        -13: [[a / 2, b / 2, 0], [-a / 2, b / 2, 0], [c * ac, 0, c * sin_ac]],
        14: [[a, 0, 0], [b * ab, b * sin_ab, 0],
             [c * ac, c * (bc - ac * ab) / sin_ab, c * high / sin_ab]],
    }[ibrav], dtype=float)


def bravais_atoms(text):
    """One of the samples of `make` with `ibrav`, cell after the table."""
    from ase import Atoms

    def value(*names, default=0.0):
        for name in names:
            found = re.search(re.escape(name) + r"\s*=\s*([-+.\d]+)", text)
            if found:
                return float(found[1])
        return default

    ibrav = int(value("ibrav"))
    if "celldm(1)" in text:
        a = value("celldm(1)") * BOHR
        b, c = a * value("celldm(2)"), a * value("celldm(3)")
        angles = [value(f"celldm({i})") for i in (4, 5, 6)]
        bc, ac, ab = angles if ibrav == 14 else (0.0, angles[1], angles[0])
    else:
        a, b, c = value(" A"), value(" B"), value(" C")
        bc, ac, ab = value("cosBC"), value("cosAC"), value("cosAB")
    rows = [r.split() for r in text[text.index("ATOMIC_POSITIONS"):].split("\n")[1:3]]
    cell = documented(ibrav, a, b, c, bc, ac, ab)
    places = [[float(x) for x in r[1:4]] for r in rows]
    return Atoms([r[0].strip("0123456789") for r in rows], scaled_positions=places, cell=cell)


def atoms_of(text, kind):
    from ase.io import read

    formats = {"Quantum ESPRESSO input": "espresso-in", "Gaussian input": "gaussian-in"}
    if kind == "Quantum ESPRESSO input" and not re.search(r"ibrav\s*=\s*0", text):
        return bravais_atoms(text)
    if kind == "FHI-aims geometry.in":
        from ase.io.aims import read_aims

        # ASE knows species by their symbols alone.
        text = re.sub(r"(?m)^(atom(?:_frac)?(?:\s+\S+){3}\s+[A-Za-z]+)\S*", r"\1", text)
        return read_aims(io.StringIO(text))
    if kind == "Gaussian input":
        # ASE takes the code of a frozen atom for a row of a Z-matrix.
        text = re.sub(r"(?m)^(\s*[A-Za-z]+\s+)(?:-1|0)(?=(?:\s+-?\d+\.\d+){3}\s*$)", r"\1", text)
    if kind == "ORCA input":
        from ase.io.orca import read_geom_orcainp

        # ASE wants no blank after the star.
        return read_geom_orcainp(io.StringIO(re.sub(r"(?m)^\*[ \t]*xyz", "*xyz", text)))
    if kind == "CASTEP cell":
        from ase.io.castep import read_castep_cell

        # ASE knows only symbols, and numbers the atoms of constraints by
        # them; CASTEP does so by species.
        text = re.sub(r"(?is)%BLOCK IONIC_CONSTRAINTS.*?%ENDBLOCK[^\n]*", "", text)
        text = re.sub(r"(?m)^(\s*)([A-Za-z]{1,2})\d+(?=\s)", r"\1\2", text)
        text = re.sub(r"(?m)^(\s*)([a-z])(?=\s)", lambda m: m[1] + m[2].upper(), text)
        return read_castep_cell(io.StringIO(text), calculator_args={"check_castep_version": False})
    return read(io.StringIO(text), format=formats[kind])


def differences(atoms, mine, cell=True):
    if atoms.get_chemical_symbols() != mine["symbols"]:
        return f"elements {atoms.get_chemical_symbols()}"
    ours, theirs = np.array(mine["positions"]), atoms.positions
    size = np.array(mine["cell"]) if mine["cell"] else None
    if size is not None and atoms.cell.rank == 3:
        # ASE may turn a cell or put the atoms into it: compared as fractions
        # and lengths.
        metric = np.abs(size @ size.T - atoms.cell.array @ atoms.cell.array.T).max()
        shift = ours @ np.linalg.inv(size) - theirs @ np.linalg.inv(atoms.cell.array)
        off = np.abs(shift - np.round(shift)).max()
        turned = np.abs(size - atoms.cell.array).max()
        return f"cell² {metric:.1e}, fractions {off:.1e}" + (
            " !!" if metric > 2e-4 or off > 1e-5 else ""
        ) + (f" (turned {turned:.1e})" if turned > 1e-4 else "")
    if size is not None and cell:
        return "no cell !!"
    off = np.abs((ours - ours[0]) - (theirs - theirs[0])).max()
    return f"positions {off:.1e}" + (" !!" if off > 1e-5 else "")


def check(path):
    with open(path, encoding="utf-8") as file:
        found = json.load(file)
    bad = unread = compared = 0
    for name, mine in sorted(found.items()):
        kind = mine["format"]
        with open(name, encoding="utf-8") as file:
            sources = {"read": (file.read(), kind), "kept": (mine["like"], kind)}
        sources |= {f"anew {k}": (text, k) for k, text in mine["anew"].items()}
        parts = []
        for what, (text, k) in sources.items():
            try:
                if text.startswith("error:"):
                    # Periodic programs cannot take a molecule.
                    parts.append(f"{what}: -" if not mine["cell"] else f"{what}: {text} !!")
                    continue
                parts.append(f"{what}: {differences(atoms_of(text, k), mine, k != 'ORCA input')}")
                compared += 1
            except Exception as error:
                unread += 1
                parts.append(f"{what}: NOT READ BY ASE {type(error).__name__}: {str(error)[:70]}")
        text = "; ".join(parts)
        bad += "!!" in text
        if "-v" not in sys.argv:
            text = "; ".join(p for p in parts if "!!" in p or "NOT READ" in p)
        if text:
            print(f"{'XX' if '!!' in text else '  '} {name.split('/')[-1]} ({kind}): {text}")
    print(f"{len(found)} files, {compared} texts agree with ASE or the table, {unread} not read by it, "
          f"{bad} files differ")


if sys.argv[1] == "make":
    make(sys.argv[2])
else:
    check(sys.argv[2])
