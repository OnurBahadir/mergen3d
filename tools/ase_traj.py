"""ASE's reading of trajectories, to check MERGEN3D's `.traj` reader and writer.

    python -I tools/ase_traj.py reference run.traj target/run.json
        Writes what ASE reads from every frame (atomic numbers, pbc, and per
        frame the positions, the cell and the energy) as JSON, for the
        ignored test `ase_reads_as_ase_does` in crates/io/tests/ase_trajectory.rs.

    python -I tools/ase_traj.py compare original.traj written.traj
        Reads both with ASE and says whether every frame has the same atoms,
        pbc, positions, cell, energy and fixed atoms; for a file MERGEN3D
        wrote (`--save-trajectory written.traj`) from the original. With
        `--every N` the written file is taken to hold every Nth frame.

    python -I tools/ase_traj.py append written.traj
        Appends a frame with ASE to a copy of the file and reads it back:
        ASE can go on writing to files MERGEN3D wrote.

Needs ASE (`pip install ase`).
"""

import json
import shutil
import sys

import numpy as np
from ase.io import Trajectory


def energy_of(atoms):
    calc = atoms.calc
    if calc is None or "energy" not in getattr(calc, "results", {}):
        return None
    return float(calc.results["energy"])


def fixed_of(atoms):
    fixed = set()
    for c in atoms.constraints:
        if type(c).__name__ == "FixAtoms":
            fixed.update(int(i) for i in c.index)
    return sorted(fixed)


def reference(path, out):
    with Trajectory(path) as traj:
        first = traj[0]
        frames = []
        for atoms in traj:
            frames.append(
                {
                    "positions": atoms.positions.ravel().tolist(),
                    "cell": np.asarray(atoms.cell).ravel().tolist(),
                    "energy": energy_of(atoms),
                }
            )
    data = {
        "numbers": first.numbers.tolist(),
        "pbc": first.pbc.tolist(),
        "fixed": fixed_of(first),
        "frames": frames,
    }
    with open(out, "w") as f:
        json.dump(data, f)
    print(f"{len(frames)} frames of {len(first)} atoms written to {out}")


def compare(original, written, every=1):
    with Trajectory(original) as a, Trajectory(written) as b:
        frames_a = list(a)[::every]
        frames_b = list(b)
    problems = []
    if len(frames_a) != len(frames_b):
        problems.append(f"{len(frames_a)} frames against {len(frames_b)}")
    worst = 0.0
    for k, (x, y) in enumerate(zip(frames_a, frames_b)):
        if (x.numbers != y.numbers).any():
            problems.append(f"frame {k}: other atoms")
        if (x.pbc != y.pbc).any():
            problems.append(f"frame {k}: pbc {x.pbc} against {y.pbc}")
        worst = max(worst, float(np.abs(x.positions - y.positions).max()))
        if not np.array_equal(np.asarray(x.cell), np.asarray(y.cell)):
            problems.append(f"frame {k}: other cell")
        if energy_of(x) != energy_of(y):
            problems.append(f"frame {k}: energy {energy_of(x)} against {energy_of(y)}")
        if fixed_of(x) != fixed_of(y):
            problems.append(f"frame {k}: fixed atoms {fixed_of(x)} against {fixed_of(y)}")
    if worst != 0.0:
        problems.append(f"positions differ by up to {worst} Å")
    for p in problems[:20]:
        print(p)
    status = "the same" if not problems else f"{len(problems)} differences"
    print(f"{len(frames_b)} frames compared: {status}")
    return not problems


def append(written):
    copy = written + ".appended.traj"
    shutil.copyfile(written, copy)
    with Trajectory(copy) as traj:
        n = len(traj)
        last = traj[-1]
    last.positions += 0.5
    with Trajectory(copy, "a") as traj:
        traj.write(last)
    with Trajectory(copy) as traj:
        assert len(traj) == n + 1, (len(traj), n)
        again = traj[-1]
        before = traj[n - 1]
    assert np.allclose(again.positions, last.positions)
    assert np.allclose(before.positions + 0.5, last.positions)
    print(f"appended frame {n + 1} to a copy ({copy}); ASE reads all {n + 1}")


if __name__ == "__main__":
    command, *args = sys.argv[1:]
    if command == "reference":
        reference(*args)
    elif command == "compare":
        every = 1
        if "--every" in args:
            i = args.index("--every")
            every = int(args[i + 1])
            del args[i : i + 2]
        sys.exit(0 if compare(*args, every=every) else 1)
    elif command == "append":
        append(*args)
    else:
        sys.exit(__doc__)
