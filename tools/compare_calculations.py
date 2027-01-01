"""Compares what MERGEN3D reads from output files with ASE and cclib.

    cargo test -p mergen3d-io --test calculation -- --ignored dump_calculations
        (MERGEN3D_DFT names the folders, MERGEN3D_DUMP the file to write)
    python -I tools/compare_calculations.py dump.json [-v]

VASP, Quantum ESPRESSO, CASTEP and FHI-aims go against ASE, Gaussian and
ORCA against cclib. Prints one line per file with the largest differences,
and what could not be compared.
"""

import json
import logging
import os
import sys
import tempfile
import warnings

import numpy as np

warnings.filterwarnings("ignore")
EV_A3_TO_GPA = 160.2176634
HARTREE = 27.211386245988


class Report:
    def __init__(self):
        self.parts = []
        self.bad = False

    def note(self, text, bad=False):
        self.parts.append(("!! " if bad else "") + text)
        self.bad |= bad

    def same(self, name, ours, theirs, limit):
        """The largest difference of two arrays, `None` where neither has it."""
        if theirs is None:
            if ours is not None:
                self.note(f"{name}: only ours")
            return
        if ours is None:
            self.note(f"{name}: only theirs", True)
            return
        a, b = np.array(ours, float), np.array(theirs, float)
        if a.shape != b.shape:
            self.note(f"{name}: shape {a.shape} against {b.shape}", True)
            return
        off = float(np.abs(a - b).max()) if a.size else 0.0
        self.note(f"{name} {off:.1e}", not off <= limit)


def against_ase(path, mine, report):
    from ase.io import read

    formats = {
        "VASP vasprun.xml": "vasp-xml",
        "VASP OUTCAR": "vasp-out",
        "Quantum ESPRESSO output": "espresso-out",
        "CASTEP output": "castep-castep",
        "FHI-aims output": "aims-output",
    }
    try:
        images = read(path, index=":", format=formats[mine["kind"]])
    except Exception as error:
        report.note(f"ASE cannot read it ({type(error).__name__}: {str(error)[:80]})")
        return
    images = images if isinstance(images, list) else [images]
    steps = mine["steps"]
    if len(images) != len(steps):
        report.note(f"{len(steps)} steps against {len(images)}", True)
        n = min(len(images), len(steps))
        images, steps = images[-n:], steps[-n:]
    if images[0].get_chemical_symbols() != mine["symbols"]:
        report.note("other elements", True)
        return
    report.note(f"{len(steps)} steps")

    def results(key):
        out = []
        for image in images:
            calc = image.calc
            value = calc.results.get(key) if calc else None
            if value is None:
                return None
            out.append(value)
        return np.array(out)

    def ours(key):
        out = [s[key] for s in steps]
        return None if any(x is None for x in out) else np.array(out)

    report.same("positions", ours("positions"), [i.positions for i in images], 2e-5)
    if any(images[0].cell.any(1)):
        report.same("cell", ours("cell"), [i.cell.array for i in images], 2e-5)
    energy, free = results("energy"), results("free_energy")
    kind = mine["kind"]
    if kind.startswith("CASTEP") and results("energy_zero_without_dispersion_correction") is None:
        # ASE looks for the dispersion-corrected energy under a name of its
        # own that does not exist, and adds the finite-basis correction to the
        # only step that has one.
        energy = results("energy_with_dispersion_correlation")
        if energy is None:
            energy = results("energy_without_dispersion_correction")
        free = None
    if kind.startswith("FHI-aims") and images[0].pbc.all() and np.abs(energy - ours("energy")).max() > 1e-6:
        # Without broadening the energy is halfway to the free energy. ASE
        # does this for metals, known by a line only newer versions write.
        with open(path, encoding="utf-8") as file:
            found = [float(l.split()[5]) for l in file if "Total energy uncorrected" in l]
        energy = (np.array(found[-len(free):]) + free) / 2
    # ASE reads Quantum ESPRESSO with the constants of 2006.
    limit = 2e-5 + (1e-7 * np.abs(energy).max() if kind.startswith("Quantum") else 0)
    report.same("energy", ours("energy"), energy, limit)
    if ours("free_energy") is None and free is not None and np.allclose(free, results("energy"), 1e-12):
        free = None
    report.same("free energy", ours("free_energy"), free, 2e-5)
    report.same("forces", ours("forces"), results("forces"), 2e-5)
    stress = results("stress")
    if stress is not None:
        stress = np.array(stress) * EV_A3_TO_GPA
        if stress.ndim == 3:
            stress = np.array([[s[0, 0], s[1, 1], s[2, 2], s[1, 2], s[0, 2], s[0, 1]] for s in stress])
    report.same("stress", ours("stress"), stress, 2e-3)
    moment = ours("magnetization")
    theirs = results("magmom")
    if theirs is not None and np.ndim(theirs) == 1 and moment is not None:
        moment = moment[:, 2]
    report.same("moment", moment, theirs, 2e-3)
    moments = ours("moments")
    theirs = results("magmoms")
    if theirs is not None and np.ndim(theirs) == 2 and moments is not None:
        moments = moments[:, :, 2]
    report.same("moments", moments, theirs, 2e-3)


def turned(ours, theirs):
    """The rotation that puts our atoms on theirs (Kabsch), and both centers."""
    a, b = ours.mean(0), theirs.mean(0)
    u, _, vt = np.linalg.svd((ours - a).T @ (theirs - b))
    sign = np.sign(np.linalg.det(u @ vt))
    return u @ np.diag([1, 1, sign]) @ vt, a, b


def against_cclib(path, mine, report):
    import re

    import cclib

    with open(path, encoding="utf-8", errors="replace") as file:
        text = file.read()
    if "Program Version 6" in text:
        # What cclib 1.8 does not know yet: a shorter section on symmetry, a
        # note under the orbitals and another heading of the frequencies. The
        # dipole, the modes' vectors and the table of the electronic cycle are
        # not compared.
        from cclib.parser.orcaparser import ORCA

        ORCA._append_scfvalues_scftargets = lambda *_: None
        text = text.replace(" Symmetry handling", " Symmetry, handling")
        text = text.replace("DIPOLE MOMENT", "DIPOLE, MOMENT")
        text = text.replace("NORMAL MODES", "NORMAL, MODES")
        text = re.sub(r"(?m)^\*Only the first.*\n", "", text)
        text = re.sub(r"applied!\)\nPoint group: .*\n +Irrep\n", "applied!)\n\n", text)
        with tempfile.TemporaryDirectory() as folder:
            copy = os.path.join(folder, "orca.out")
            with open(copy, "w", encoding="utf-8") as file:
                file.write(text)
            data = cclib.io.ccread(copy, loglevel=logging.CRITICAL)
    else:
        data = cclib.io.ccread(path, loglevel=logging.CRITICAL)
    if data is None:
        report.note("cclib cannot read it")
        return
    steps = mine["steps"]
    numbers = [int(z) for z in data.atomnos]
    from ase.data import chemical_symbols

    if [chemical_symbols[z] for z in numbers] != mine["symbols"]:
        report.note("other elements", True)
        return
    coords = np.array(data.atomcoords)
    turns = [np.eye(3)] * len(steps)
    if len(coords) != len(steps):
        report.note(f"{len(steps)} steps against {len(coords)}", True)
    else:
        report.note(f"{len(steps)} steps")
        # cclib turns Gaussian's atoms and forces to the principal axes.
        own = []
        for i, (step, theirs) in enumerate(zip(steps, coords)):
            at = np.array(step["positions"])
            if mine["kind"].startswith("Gaussian"):
                turns[i], a, b = turned(at, theirs)
                at = (at - a) @ turns[i] + b
            own.append(at)
        report.same("positions", own, coords, 2e-5)
    energies = np.array(data.scfenergies)
    for name in ("mpenergies", "ccenergies"):
        if hasattr(data, name):
            energies = np.array(getattr(data, name)).reshape(len(energies), -1)[:, -1]
    mine_e = [s["energy"] for s in steps]
    if len(energies) == len(mine_e):
        # cclib's hartree differs in the eighth digit.
        report.same("energy", mine_e, energies * (HARTREE / 27.21138505), 2e-2)
        report.same("energy as is", mine_e, energies, 2e-2)
    else:
        report.note(f"{len(mine_e)} energies against {len(energies)}", True)
    if hasattr(data, "grads"):
        # Gaussian writes forces, which cclib keeps as they are.
        grads = np.array(data.grads) * (1 if mine["kind"].startswith("Gaussian") else -1)
        # ORCA ends a relaxation with an energy without forces.
        found = [(np.array(s["forces"]), t) for s, t in zip(steps, turns) if s["forces"]]
        if len(found) != len(grads):
            report.note(f"forces: {len(found)} against {len(grads)}", True)
        else:
            forces = np.array([f @ t for f, t in found])
            report.same("forces", forces * (0.529177210903 / HARTREE), grads, 1e-6)
    if hasattr(data, "vibfreqs"):
        modes = mine["modes"]
        if modes is None:
            report.note("modes: only theirs", True)
            return
        cm = np.array(modes["frequencies"]) * 33.3564095198152
        order = np.argsort(data.vibfreqs, kind="stable")
        report.same("frequencies", cm, np.array(data.vibfreqs)[order], 2e-3)
        if hasattr(data, "vibdisps") and modes["vectors"]:
            masses = np.sqrt(np.array(modes["masses"]))[:, None]
            worst = 0.0
            for ours, theirs in zip(modes["vectors"], np.array(data.vibdisps)[order]):
                a = (np.array(ours) / masses @ turns[-1]).ravel()
                b = np.array(theirs).ravel()
                a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
                worst = max(worst, 1 - a @ b)
            report.note(f"vectors 1-cos {worst:.1e}", worst > 1e-3)
        if modes["vectors"]:
            flat = np.array(modes["vectors"]).reshape(len(cm), -1)
            off = np.abs(flat @ flat.T - np.eye(len(cm))).max()
            report.note(f"vectors orthonormal to {off:.1e}", off > 1e-2)
    elif mine["modes"]:
        report.note("modes: only ours")


def main():
    with open(sys.argv[1], encoding="utf-8") as file:
        found = json.load(file)
    verbose = "-v" in sys.argv
    only = [a for a in sys.argv[2:] if a != "-v"]
    bad = count = 0
    for path, mine in sorted(found.items()):
        if only and not any(o in path for o in only):
            continue
        count += 1
        report = Report()
        name = "/".join(path.split("/")[-2:])
        if "error" in mine:
            report.note(f"error: {mine['error']}", True)
        else:
            if verbose:
                print(f"\n== {name}: {mine['kind']} {mine['version']}, {mine['task']}, {mine['outcome']}")
                print("   " + "; ".join(f"{k}: {v}" for k, v in mine["settings"]))
                for w in mine["warnings"]:
                    print("   warning:", w)
            try:
                if mine["kind"].startswith(("Gaussian", "ORCA")):
                    against_cclib(path, mine, report)
                else:
                    against_ase(path, mine, report)
            except Exception as error:
                report.note(f"{type(error).__name__}: {error}", True)
        bad += report.bad
        print(f"{'XX' if report.bad else 'ok'} {name}: " + "; ".join(report.parts))
    if not count:
        sys.exit("no files to compare")
    print(f"{count} files compared, {bad} differ")


main()
