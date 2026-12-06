"""Fetch a fixed, varied sample of CIF files from the Crystallography Open
Database (https://www.crystallography.net/cod/), whose data are in the public
domain (CC0).

Usage:
    python -I tools/fetch_cod_corpus.py tests/corpus/cod

Candidate IDs come from a seeded generator, so the sample is reproducible;
files already on disk are kept. Only entries with atom coordinates and under
MAX_BYTES are taken.
"""

import pathlib
import random
import sys
import time
import urllib.error
import urllib.request

# (first id, last id, files wanted). COD's numbering blocks differ in source
# and CIF dialect: 1xxxxxx mixed literature, 2xxxxxx IUCr journals, 4xxxxxx
# ACS journals, 7xxxxxx RSC journals, 9xxxxxx the American Mineralogist
# database (inorganic, high symmetry, much partial occupancy).
BLOCKS = [
    (1000000, 1570000, 60),
    (2000000, 2243000, 40),
    (4000000, 4346000, 45),
    (7000000, 7247000, 35),
    (9000000, 9017500, 120),
]
MAX_BYTES = 150_000
SEED = 20261205
# The main server, then COD's official mirror at the University of Granada.
SERVERS = [
    "https://www.crystallography.net/cod/{}.cif",
    "https://qiserver.ugr.es/cod/{}.cif",
]
HEADERS = {"User-Agent": "MERGEN3D-test-corpus/0.1 (python-urllib)"}


def pick_server() -> str:
    """The first server that answers for a known entry."""
    for url in SERVERS:
        try:
            request = urllib.request.Request(url.format(1000041), headers=HEADERS)
            with urllib.request.urlopen(request, timeout=15) as response:
                response.read(64)
            return url
        except (urllib.error.URLError, TimeoutError):
            print(f"unreachable: {url.format('…')}", flush=True)
    sys.exit("no COD server is reachable")


def fetch(url: str, cod_id: int) -> bytes | None:
    request = urllib.request.Request(url.format(cod_id), headers=HEADERS)
    for attempt in range(2):
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                return response.read(MAX_BYTES + 1)
        except urllib.error.HTTPError as error:
            if error.code == 404:
                return None
        except (urllib.error.URLError, TimeoutError):
            pass
        time.sleep(2 + 3 * attempt)
    return None


def usable(body: bytes) -> bool:
    lower = body.lower()
    return (
        len(body) <= MAX_BYTES
        and b"data_" in lower
        and (b"_atom_site_fract_x" in lower or b"_atom_site_cartn_x" in lower)
    )


def main() -> None:
    out = pathlib.Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    url = pick_server()
    print(f"server: {url.format('…')}", flush=True)
    rng = random.Random(SEED)
    for first, last, wanted in BLOCKS:
        have = sum(1 for p in out.glob("*.cif") if p.stem.isdigit() and first <= int(p.stem) <= last)
        tried: set[int] = set()
        while have < wanted and len(tried) < wanted * 25:
            cod_id = rng.randint(first, last)
            if cod_id in tried:
                continue
            tried.add(cod_id)
            path = out / f"{cod_id}.cif"
            if path.exists():
                continue
            body = fetch(url, cod_id)
            time.sleep(0.25)
            if body is None or not usable(body):
                continue
            path.write_bytes(body)
            have += 1
            print(f"{first // 1000000}xxxxxx  {have:3}/{wanted}  {cod_id}  {len(body) // 1024} KiB", flush=True)
        print(f"block {first}: {have} files after {len(tried)} tries", flush=True)


if __name__ == "__main__":
    main()
