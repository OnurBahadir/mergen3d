"""Fetch real output files of DFT and quantum-chemistry programs, to try the
readers of Phase 8 on. They stay on this machine: the folder is ignored by git.

Usage:
    python -I tools/fetch_dft_files.py tests/corpus/dft

The files come from the test data of four open projects, at fixed commits:
pymatgen (MIT), aiida-quantumespresso (MIT), NOMAD's electronic-parsers
(Apache-2.0) and cclib (BSD-3-Clause). Files already on disk are kept.
"""

import concurrent.futures
import pathlib
import sys
import urllib.request

MAX_TOTAL = 20_000_000
HEADERS = {"User-Agent": "MERGEN3D-test-corpus/0.1 (python-urllib)"}

VASP = "test-files/io/vasp"
PW = "tests/parsers/fixtures/pw"
# folder on disk: (repository, commit, files there)
SOURCES = {
    "vasp": (
        "materialsproject/pymatgen",
        "349ab92fdd819c52a5f55a5226ab8dd958fe07af",
        [
            f"{VASP}/fixtures/relaxation/vasprun.xml.gz",
            f"{VASP}/fixtures/relaxation/OUTCAR",
            f"{VASP}/fixtures/scan_relaxation/vasprun.xml.gz",
            f"{VASP}/fixtures/scan_relaxation/OUTCAR",
            f"{VASP}/fixtures/fe_monomer/vasprun.xml.gz",
            f"{VASP}/fixtures/fe_monomer/OUTCAR",
            f"{VASP}/outputs/vasprun.LiF.xml.gz",
            f"{VASP}/outputs/vasprun.bad.xml.gz",
            f"{VASP}/outputs/vasprun.md.xml.gz",
            f"{VASP}/outputs/vasprun.ml_md.xml.gz",
            f"{VASP}/outputs/vasprun.dfpt.phonon.xml.gz",
            f"{VASP}/outputs/vasprun.magmom_ldau.xml.gz",
            f"{VASP}/outputs/vasprun.hse06.xml.gz",
            f"{VASP}/outputs/vasprun.xml.gz",
            f"{VASP}/outputs/OUTCAR.gz",
            f"{VASP}/outputs/OUTCAR.Al",
            f"{VASP}/outputs/OUTCAR.BaTiO3.polar",
            f"{VASP}/outputs/OUTCAR.NiO_SOC.gz",
            f"{VASP}/outputs/OUTCAR_merged_numbers",
            f"{VASP}/outputs/OUTCAR_merged_numbers2",
            f"{VASP}/outputs/OUTCAR_vasp_6.3.gz",
            f"{VASP}/outputs/OUTCAR.stopped.gz",
            f"{VASP}/outputs/CHGCAR.nospin.gz",
            f"{VASP}/outputs/CHGCAR.spin.gz",
            f"{VASP}/outputs/CHGCAR.NiO_SOC.gz",
            f"{VASP}/outputs/LOCPOT.gz",
            f"{VASP}/outputs/ELFCAR.gz",
        ],
    ),
    "espresso": (
        "aiidateam/aiida-quantumespresso",
        "22f978c1008b1b1e25c84f154d3130c60da020ff",
        [
            f"{PW}/default/aiida.out",
            f"{PW}/default_xml_260128/aiida.out",
            f"{PW}/relax_success/aiida.out",
            f"{PW}/relax_v75/aiida.out",
            f"{PW}/fixed_coords_relax/aiida.out",
            f"{PW}/vcrelax_success_fractional/aiida.out",
            f"{PW}/vcrelax_success/aiida.out",
            f"{PW}/vcrelax_v75/aiida.out",
            f"{PW}/vcrelax_failed_not_converged_nstep/aiida.out",
            f"{PW}/magnetic_moments_v68/aiida.out",
        ],
    ),
    "castep": (
        "nomad-coe/electronic-parsers",
        "2a342dfeb27b75d8867edc947a1ccd1a88121576",
        [
            "tests/data/castep/Dispersions/Si2.cell",
            "tests/data/castep/Dispersions/Si2.castep",
            "tests/data/castep/Fe.castep",
            "tests/data/castep/Si2_opt.castep",
            "tests/data/castep/Si8-md-NPT.castep",
            "tests/data/castep/TiO2-geom.castep",
            "tests/data/castep/BC2N-Pmm2-Raman.castep",
        ],
    ),
    "aims": (
        "nomad-coe/electronic-parsers",
        "2a342dfeb27b75d8867edc947a1ccd1a88121576",
        [
            "tests/data/fhiaims/CeO2_dftu/geometry.in",
            "tests/data/fhiaims/CeO2_dftu/aims_CC.out",
            "tests/data/fhiaims/Fe_scf_spinpol/out.out",
            "tests/data/fhiaims/HO_md/H2O_periodic_MD.out",
            "tests/data/fhiaims/Si_geomopt/out.out",
        ],
    ),
    "gaussian": (
        "cclib/cclib",
        "80220be414054a28fd7bff5f25d3cffbc680be88",
        [
            "data/Gaussian/basicGaussian16/dvb_gopt.gjf",
            "data/Gaussian/basicGaussian16/dvb_gopt.out",
            "data/Gaussian/basicGaussian16/dvb_ir.out",
            "data/Gaussian/basicGaussian16/dvb_un_sp.log",
            "data/Gaussian/basicGaussian16/Mo4OCl4-sp.log",
            "data/Gaussian/basicGaussian09/dvb_ir.out",
        ],
    ),
    "orca": (
        "cclib/cclib",
        "80220be414054a28fd7bff5f25d3cffbc680be88",
        [
            "data/ORCA/basicORCA6.0/dvb_gopt.inp",
            "data/ORCA/basicORCA6.0/dvb_gopt.out",
            "data/ORCA/basicORCA6.0/dvb_ir.out",
            "data/ORCA/basicORCA6.0/dvb_sp_un_hf.out",
            "data/ORCA/basicORCA5.0/dvb_ir.out",
        ],
    ),
}


def local_name(path):
    """A file's own name, or its folder's when many share the name."""
    *_, folder, name = path.split("/")
    if "fixtures" in path:
        return f"{folder}-{name}" if name != "aiida.out" else f"{folder}.out"
    if folder[:5] == "basic":
        return f"{folder[5:]}-{name}"
    if "fhiaims" in path:
        return f"{folder}-{name}"
    return name


def fetch(job):
    target, url = job
    if target.exists():
        return target, target.stat().st_size, False
    request = urllib.request.Request(url, headers=HEADERS)
    with urllib.request.urlopen(request, timeout=60) as reply:
        data = reply.read(MAX_TOTAL + 1)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(data)
    return target, len(data), True


def main():
    root = pathlib.Path(sys.argv[1])
    jobs = [
        (root / folder / local_name(path), f"https://raw.githubusercontent.com/{repo}/{commit}/{path}")
        for folder, (repo, commit, paths) in SOURCES.items()
        for path in paths
    ]
    assert len({target for target, _ in jobs}) == len(jobs), "two files of one name"
    total = new = 0
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for target, size, fetched in pool.map(fetch, jobs):
            total += size
            new += fetched
            print(f"{size:>9} {target.as_posix()}")
            if total > MAX_TOTAL:
                raise SystemExit("more than expected: stopped")
    print(f"{len(jobs)} files, {total / 1e6:.1f} MB, {new} fetched now")


if __name__ == "__main__":
    main()
