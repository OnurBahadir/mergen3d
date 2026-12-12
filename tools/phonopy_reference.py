"""Reference phonon modes and modulations from phonopy.

For a few small crystals whose force constants come from a spring model
(central springs between neighbors), phonopy writes band.yaml, mesh.yaml and
qpoints.yaml with eigenvectors, and the modulations of chosen modes, into
`<out>/<crystal>/`. The tests read the yaml files and compare MERGEN3D's
supercell displacements with `modulations.ref`. Needs phonopy:

    python -m venv target/phonopy-venv
    target/phonopy-venv/Scripts/pip install phonopy
    target/phonopy-venv/Scripts/python -I tools/phonopy_reference.py crates/io/tests/phonopy

`modulations.ref`, one block per mode:

    mode <q0> <q1> <q2> <band from 1> <amplitude> <phase in degrees> <n1> <n2> <n3>
    <atoms in the supercell>
    <x y z (Cartesian, Å)> <Re ux> <Im ux> <Re uy> <Im uy> <Re uz> <Im uz>
    ...

The amplitude is phonopy's (√amu·Å, divided by the square root of the
supercell's atom count); the displacement of an atom is the real part.
"""

import os
import sys
from importlib.metadata import version
from pathlib import Path

import numpy as np
from phonopy import Phonopy
from phonopy.structure.atoms import PhonopyAtoms


def spring_force_constants(supercell, springs, cutoff):
    """Force constants of central springs: for every pair of atoms closer
    than `cutoff` (all periodic images), -k r̂r̂ᵀ between them and the
    opposite on each atom itself, so the acoustic sum rule holds."""
    cell = supercell.cell
    positions = supercell.positions
    symbols = supercell.symbols
    n = len(positions)
    fc = np.zeros((n, n, 3, 3))
    reach = [int(np.ceil(cutoff / np.linalg.norm(cell[i]))) + 1 for i in range(3)]
    shifts = np.array(
        [
            [a, b, c]
            for a in range(-reach[0], reach[0] + 1)
            for b in range(-reach[1], reach[1] + 1)
            for c in range(-reach[2], reach[2] + 1)
        ],
        dtype=float,
    ) @ cell
    for i in range(n):
        for j in range(n):
            d = positions[j] + shifts - positions[i]
            r = np.linalg.norm(d, axis=1)
            for vector, length in zip(d, r):
                if length < 1e-8 or length > cutoff:
                    continue
                k = springs(symbols[i], symbols[j], length)
                if k == 0.0:
                    continue
                unit = vector / length
                block = -k * np.outer(unit, unit)
                fc[i, j] += block
                fc[i, i] -= block
    return fc


def rock_salt():
    a = 5.64
    fcc = np.array([[0, 0, 0], [0, 0.5, 0.5], [0.5, 0, 0.5], [0.5, 0.5, 0]])
    positions = np.vstack([fcc, fcc + [0.5, 0, 0]]) % 1.0
    cell = PhonopyAtoms(
        symbols=["Na"] * 4 + ["Cl"] * 4, cell=np.eye(3) * a, scaled_positions=positions
    )

    def springs(s, t, r):
        if s != t and r < 3.0:
            return 1.5
        if s == t == "Na" and r < 4.1:
            return 0.3
        if s == t == "Cl" and r < 4.1:
            return 0.2
        return 0.0

    gamma, x, k, l = [0, 0, 0], [0.5, 0, 0.5], [0.375, 0.375, 0.75], [0.5, 0.5, 0.5]
    return dict(
        unitcell=cell,
        supercell=[2, 2, 2],
        primitive="F",
        springs=springs,
        cutoff=4.1,
        path=[[gamma, x, k, gamma, l]],
        labels=["$\\Gamma$", "X", "K", "$\\Gamma$", "L"],
        mesh=[4, 4, 4],
        qpoints=[gamma, x, l, [1 / 3, 0, 0], [0.25, 0.5, 0.75]],
        # Bands from 0; the last is degenerate (three optical modes at Γ).
        modes=[
            (x, 2, 1.0, 0.0, [2, 1, 2]),
            (x, 5, 1.0, 37.0, [2, 1, 2]),
            (l, 2, 2.0, 0.0, [2, 2, 2]),
            ([1 / 3, 0, 0], 2, 1.0, 90.0, [3, 1, 1]),
            ([0.25, 0.5, 0.75], 2, 1.5, 0.0, [4, 2, 4]),
            (gamma, 3, 1.0, 0.0, [1, 1, 1]),
        ],
        eigenvectors=True,
    )


def wurtzite():
    a, c, u = 3.25, 5.21, 0.382
    cell = PhonopyAtoms(
        symbols=["Zn", "Zn", "O", "O"],
        cell=[[a, 0, 0], [-a / 2, a * np.sqrt(3) / 2, 0], [0, 0, c]],
        scaled_positions=[
            [1 / 3, 2 / 3, 0],
            [2 / 3, 1 / 3, 0.5],
            [1 / 3, 2 / 3, u],
            [2 / 3, 1 / 3, 0.5 + u],
        ],
    )

    def springs(s, t, r):
        if s != t and r < 2.1:
            return 2.0
        if s == t == "Zn" and r < 3.4:
            return 0.25
        if s == t == "O" and r < 3.4:
            return 0.15
        return 0.0

    gamma, m, k, a_point = [0, 0, 0], [0.5, 0, 0], [1 / 3, 1 / 3, 0], [0, 0, 0.5]
    return dict(
        unitcell=cell,
        supercell=[3, 3, 2],
        primitive="P",
        springs=springs,
        cutoff=3.4,
        path=[[gamma, m, k, gamma, a_point]],
        labels=["$\\Gamma$", "M", "K", "$\\Gamma$", "A"],
        mesh=[3, 3, 2],
        qpoints=[gamma, m, k, a_point],
        modes=[
            (k, 2, 1.0, 0.0, [3, 3, 1]),
            (m, 7, 1.0, 120.0, [2, 1, 1]),
            (a_point, 10, 1.0, 0.0, [1, 1, 2]),
            (gamma, 11, 1.0, 0.0, [1, 1, 1]),
        ],
        eigenvectors=True,
        compression="lzma",
    )


def unstable_cesium_chloride():
    a = 4.12
    cell = PhonopyAtoms(
        symbols=["Cs", "Cl"], cell=np.eye(3) * a, scaled_positions=[[0, 0, 0], [0.5, 0.5, 0.5]]
    )

    def springs(s, t, r):
        if s != t and r < 3.7:
            return 1.0
        if s == t == "Cs" and r < 4.2:
            return -0.45
        if s == t == "Cl" and r < 4.2:
            return 0.1
        return 0.0

    gamma, x, m, r = [0, 0, 0], [0, 0.5, 0], [0.5, 0.5, 0], [0.5, 0.5, 0.5]
    return dict(
        unitcell=cell,
        supercell=[3, 3, 3],
        primitive="P",
        springs=springs,
        cutoff=4.2,
        path=[[gamma, x, m, gamma, r]],
        labels=["$\\Gamma$", "X", "M", "$\\Gamma$", "R"],
        mesh=None,
        qpoints=[gamma, x, m, r],
        # The first is imaginary (and degenerate).
        modes=[(m, 0, 1.0, 0.0, [2, 2, 1]), (m, 2, 1.0, 0.0, [2, 2, 1]), (r, 3, 1.0, 0.0, [2, 2, 2])],
        # The band structure without eigenvectors: only frequencies. The
        # structure of qpoints.yaml comes from phonopy.yaml.
        eigenvectors=False,
        phonopy_yaml=True,
    )


CRYSTALS = {"nacl": rock_salt, "zno": wurtzite, "cscl": unstable_cesium_chloride}


def write_modulations(phonon, spec, path):
    lines = [f"# phonopy {version('phonopy')} modulations"]
    for q, band, amplitude, phase, dimension in spec["modes"]:
        modulation = phonon.run_modulations(dimension, [[q, band, amplitude, phase]])
        u, supercell = modulation.modulations[0], modulation.supercell
        # The eigenvector qpoints.yaml has for this mode must be the one the
        # modulation used, up to a phase (which the modulation fixes).
        index = next(i for i, p in enumerate(spec["qpoints"]) if np.allclose(p, q))
        written = phonon.qpoints.eigenvectors[index][:, band]
        overlap = abs(np.vdot(written, modulation.eigenvectors[0]))
        assert overlap > 1 - 1e-10, (q, band, overlap)
        lines.append(
            "mode {:.12f} {:.12f} {:.12f} {} {} {} {} {} {}".format(
                *q, band + 1, amplitude, phase, *dimension
            )
        )
        lines.append(str(len(u)))
        for position, d in zip(supercell.positions, u):
            values = [*position] + [v for c in d for v in (c.real, c.imag)]
            lines.append(" ".join(f"{v:.12f}" for v in values))
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def make(name, spec, out):
    out.mkdir(parents=True, exist_ok=True)
    phonon = Phonopy(
        spec["unitcell"], supercell_matrix=np.diag(spec["supercell"]), primitive_matrix=spec["primitive"]
    )
    phonon.force_constants = spring_force_constants(phonon.supercell, spec["springs"], spec["cutoff"])
    eigenvectors = spec["eigenvectors"]
    compression = spec.get("compression")

    cwd = os.getcwd()
    os.chdir(out)
    try:
        from phonopy.phonon.band_structure import get_band_qpoints_and_path_connections

        qpoints, connections = get_band_qpoints_and_path_connections(spec["path"], npoints=9)
        phonon.run_band_structure(
            qpoints, with_eigenvectors=eigenvectors, path_connections=connections, labels=spec["labels"]
        )
        phonon.write_yaml_band_structure(compression=compression)
        if spec["mesh"] is not None:
            phonon.run_mesh(spec["mesh"], with_eigenvectors=True, is_gamma_center=True)
            phonon.write_yaml_mesh()
        phonon.run_qpoints(spec["qpoints"], with_eigenvectors=True)
        phonon.write_yaml_qpoints_phonon()
    finally:
        os.chdir(cwd)

    if spec.get("phonopy_yaml"):
        phonon.save(out / "phonopy.yaml", settings={"force_constants": False})
    write_modulations(phonon, spec, out / "modulations.ref")
    # The repository keeps LF line endings; phonopy writes CRLF on Windows.
    for path in out.iterdir():
        if path.suffix in (".yaml", ".ref"):
            path.write_bytes(path.read_bytes().replace(b"\r\n", b"\n"))
    frequencies = phonon.qpoints.frequencies
    print(f"{name}: {len(phonon.primitive)} atoms in the primitive cell; frequencies (THz) at the q-points:")
    for q, f in zip(spec["qpoints"], frequencies):
        print("  ", np.round(q, 4), np.round(f, 3))


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = Path(sys.argv[1])
    for name, spec in CRYSTALS.items():
        make(name, spec(), out / name)


if __name__ == "__main__":
    main()
