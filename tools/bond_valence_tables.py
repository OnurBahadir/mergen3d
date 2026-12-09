"""Writes crates/analysis/src/bv_tables.rs from pymatgen's bond-valence data.

Run with the Python of an environment where pymatgen is installed:

    python tools/bond_valence_tables.py

The tables are pymatgen's (MIT licence, quoted in the generated file):
- core/bvparam_1991.yaml: Brese & O'Keeffe's element parameters r and c,
- core/icsd_bv.yaml: bond-valence sums mined from the ICSD (mean and spread
  for each oxidation state) and how often each oxidation state occurs,
- the Pauling electronegativities of pymatgen's periodic table.
"""

import os
import re
import sys
from pathlib import Path

from importlib.metadata import distribution, version

import pymatgen.core
from monty.serialization import loadfn
from pymatgen.core import Element, Species

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates" / "analysis" / "src" / "bv_tables.rs"
CORE = Path(os.path.dirname(pymatgen.core.__file__))
VERSION = version("pymatgen")

ELECTRONEGATIVE = "H B C Si N P As Sb O S Se Te F Cl Br I".split()


def licence_text():
    for file in distribution("pymatgen").files or []:
        if file.name.upper().startswith("LICENSE"):
            return Path(file.locate()).read_text(encoding="utf-8")
    sys.exit("pymatgen's LICENSE file not found")


def species(text):
    sp = Species.from_str(text)
    return sp.Z, int(sp.oxi_state)


def main():
    params = loadfn(CORE / "bvparam_1991.yaml")
    icsd = loadfn(CORE / "icsd_bv.yaml")

    rows = []
    for symbol, value in params.items():
        el = Element(symbol)
        x = el.X
        if x != x:  # NaN: no electronegativity
            sys.exit(f"{symbol} has no electronegativity")
        rows.append((el.Z, symbol, value["r"], value["c"], x))
    rows.sort()

    sums = []
    for text, data in icsd["bvsum"].items():
        z, oxi = species(text)
        prior = icsd["occurrence"].get(text)
        if prior is None:
            continue
        sums.append((z, oxi, data["mean"], data["std"], prior, text))
    sums.sort()

    lines = []
    lines.append("//! Bond-valence tables, generated from the data files of pymatgen "
                 f"{VERSION}")
    lines.append("//! by `tools/bond_valence_tables.py`; do not edit by hand.")
    lines.append("//!")
    lines.append("//! - [`PARAMETERS`]: Brese & O'Keeffe's element parameters r (Å) and c, from which")
    lines.append("//!   the R₀ of any cation–anion pair follows (O'Keeffe & Brese (1991), *J. Am. Chem.")
    lines.append("//!   Soc.* 113, 3226–3229), with each element's Pauling electronegativity.")
    lines.append("//! - [`ICSD_SUMS`]: for each oxidation state, the mean and spread of the bond-valence")
    lines.append("//!   sums pymatgen mined from the ICSD (with b = 0.31 Å), and how often the state")
    lines.append("//!   occurs there.")
    lines.append("//! - [`ELECTRONEGATIVE`]: the elements O'Keeffe & Brese treat as anions.")
    lines.append("//!")
    lines.append("//! pymatgen's licence, which covers these values as it distributes them:")
    lines.append("//!")
    for line in licence_text().strip().splitlines():
        lines.append(("//! " + line).rstrip())
    lines.append("")
    lines.append("/// `(Z, r, c, Pauling electronegativity)`, sorted by Z.")
    lines.append("#[rustfmt::skip]")
    lines.append(f"pub const PARAMETERS: [(u8, f64, f64, f64); {len(rows)}] = [")
    for z, symbol, r, c, x in rows:
        lines.append(f"    ({z}, {float(r)!r}, {float(c)!r}, {float(x)!r}), // {symbol}")
    lines.append("];")
    lines.append("")
    lines.append("/// `(Z, oxidation state, mean sum, spread, occurrences)`, sorted by Z and state.")
    lines.append("#[rustfmt::skip]")
    lines.append(f"pub const ICSD_SUMS: [(u8, i8, f64, f64, f64); {len(sums)}] = [")
    for z, oxi, mean, std, prior, text in sums:
        lines.append(f"    ({z}, {oxi}, {float(mean)!r}, {float(std)!r}, {float(prior)!r}), // {text}")
    lines.append("];")
    lines.append("")
    zs = sorted(Element(s).Z for s in ELECTRONEGATIVE)
    lines.append("/// Atomic numbers of H B C Si N P As Sb O S Se Te F Cl Br I.")
    lines.append(f"pub const ELECTRONEGATIVE: [u8; {len(zs)}] = {zs!r};")
    lines.append("")
    text = "\n".join(lines)
    text = re.sub(r"\[(\d+(, \d+)*)\];", r"[\1];", text)
    OUT.write_bytes(text.encode("utf-8"))
    print(f"wrote {OUT.name}: {len(rows)} elements, {len(sums)} oxidation states")


if __name__ == "__main__":
    main()
