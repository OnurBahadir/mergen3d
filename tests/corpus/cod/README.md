# COD test corpus

300 CIF files (3.7 MB) from the [Crystallography Open Database](https://www.crystallography.net/cod/)
(COD). COD data are in the public domain (CC0); each file keeps its COD ID as its name, so
`9008460.cif` is <https://www.crystallography.net/cod/9008460.html>.

The sample is drawn from COD's numbering blocks, which differ in source and CIF dialect:

| Block     | Source                                    | Files |
|-----------|-------------------------------------------|-------|
| 1xxxxxx   | mixed literature                          | 60    |
| 2xxxxxx   | IUCr journals                             | 40    |
| 4xxxxxx   | ACS journals                              | 45    |
| 7xxxxxx   | RSC journals                              | 35    |
| 9xxxxxx   | American Mineralogist database (minerals) | 120   |

Only entries with atom coordinates and under 150 kB are taken. The IDs come from a seeded
generator, so `tools/fetch_cod_corpus.py` reproduces the same sample. It tries the main COD server
first, then COD's official mirror at the University of Granada (`qiserver.ugr.es`). The first
download (2026-12-05) came from the mirror because the main server refused connections:

```
python -I tools/fetch_cod_corpus.py tests/corpus/cod
```

`spglib-reference.json` holds spglib's answer for each structure, for the cell MERGEN3D gives
moyo. To regenerate it after a reader change (`pip install spglib`; the file was made with
spglib 2.8.0):

```
cargo test -p mergen3d-io --test corpus -- --ignored dump_symmetry_inputs
python tools/spglib_reference.py target/corpus-symmetry-inputs.json tests/corpus/cod/spglib-reference.json
```

The tests in `crates/io/tests/corpus.rs` check that:

- every file reads;
- every structure survives writing and reading in each format;
- the detected space group, symmetry orbits and site symmetries match spglib's;
- the Wyckoff letters match spglib's up to a consistent renaming. The two programs may place the
  origin differently: spinel is 8a/16d/32e for one and 8b/16c/32e for the other.

Most files also declare their space group. The detected group agrees for 299 of 300. The
exception, `9016568.cif` (ammonium chlorite, declared P4bm), lists only its N and Cl atoms;
without the O and H atoms the structure really is P4mm, and spglib agrees.
