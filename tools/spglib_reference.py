"""Compute spglib reference symmetry for the test corpus.

The Rust side collapses each corpus structure into the cell it gives moyo
(lattice rows, fractional positions, mixture types) and dumps them:

    cargo test -p mergen3d-io --test corpus -- --ignored dump_symmetry_inputs

This script runs spglib on exactly those cells and writes what the corpus
test compares against:

    python tools/spglib_reference.py target/corpus-symmetry-inputs.json tests/corpus/cod/spglib-reference.json
"""

import json
import sys

import spglib


def field(dataset, name):
    # spglib >= 2.5 returns an object, older versions a dict.
    return getattr(dataset, name) if hasattr(dataset, name) else dataset[name]


def main() -> None:
    source, target = sys.argv[1], sys.argv[2]
    with open(source, encoding="utf-8") as f:
        inputs = json.load(f)
    symprec = inputs["symprec"]
    results = {}
    failures = []
    for entry in inputs["structures"]:
        cell = (entry["lattice"], entry["positions"], entry["types"])
        dataset = spglib.get_symmetry_dataset(cell, symprec=symprec)
        if dataset is None:
            failures.append(entry["key"])
            continue
        results[entry["key"]] = {
            "positions": len(entry["positions"]),
            "number": int(field(dataset, "number")),
            "hall_number": int(field(dataset, "hall_number")),
            "international": str(field(dataset, "international")),
            "wyckoffs": "".join(field(dataset, "wyckoffs")),
            "site_symmetry_symbols": [str(s) for s in field(dataset, "site_symmetry_symbols")],
            "crystallographic_orbits": [int(i) for i in field(dataset, "crystallographic_orbits")],
        }
    output = {
        "generator": f"spglib {spglib.__version__}",
        "symprec": symprec,
        "failures": failures,
        "results": results,
    }
    with open(target, "w", encoding="utf-8", newline="\n") as f:
        json.dump(output, f, indent=1, sort_keys=True)
        f.write("\n")
    print(f"{len(results)} structures, {len(failures)} spglib failures -> {target}")


if __name__ == "__main__":
    main()
