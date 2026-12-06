# Changelog

Each release closes a development phase of [PLAN.md](PLAN.md) (in Turkish). Measurements are
from the reference machine: RTX 3050 8 GB, i3-12100F, Vulkan.

## v0.1.0 — Phases 0–3: a fast crystal structure viewer

The first release: a structure viewer meant to match VESTA's structure display, much faster.

### Files
- Reads and writes CIF 1.1 (and CIF 2.0 syntax), VASP POSCAR/CONTCAR, XYZ and extended XYZ,
  PDB and MDL Molfile/SD files, also compressed with gzip, xz, bzip2 or zstd. Formats are
  recognized by name and by content.
- Symmetry from CIF operation lists, Hall or Hermann–Mauguin symbols or the IT number; the
  space group and Wyckoff positions are detected with moyo. All 300 CIF files of a COD test
  corpus give the same space group as spglib.
- Magnetic CIF (`.mcif`) moments with magnetic operations and time reversal.
- `.mergen` project files: one ZIP archive with the structure files, byte for byte, and the
  phases, view, camera and measurements.

### Display
- Deferred renderer: ray-cast sphere and bond impostors, GPU occlusion culling, ambient
  occlusion, soft shadows, AgX tone mapping and temporal anti-aliasing, in realistic,
  classic or stylized lighting.
- 1,026,895 atoms with 3,738,594 bonds at 71 FPS offscreen at 2560x1440, and 84 FPS in a
  1600x900 window with the UI.
- Ball & stick, space filling, polyhedral, wireframe and stick styles; partial occupancies
  as pie-sliced spheres; unit cell, boundary ranges with bonded neighbours or whole
  molecules beyond them.
- Bond rules per element pair, from a pair table, bond-valence ranges and covalent radii.
- Coordination polyhedra with distortion measures; displacement ellipsoids; lattice planes;
  hydrogen bonds; arrows for forces and magnetic moments; distance, angle and dihedral
  measurements kept in the scene.
- Order-independent transparency (weighted blended OIT) for polyhedra and planes.
- Several phases drawn over one another, each placed by a translation and an axis mapping,
  with its own visibility, style and boundary.

### Interface
- "Instrument" look: graphite panels, cyan accent, Å rulers, readouts and an axis compass.
- Picking, selection by click, box, lasso, element, site, Wyckoff position or symmetry
  equivalence; hiding; labels; hover cards.
- Atoms table for millions of rows with sorting, filters (`Ti O1`, `#1-100`, `z>0.5`) and
  selection kept in step with the 3D view; Summary and Symmetry panels.
- Tabs: each file in its own tab, with its own view; only the shown tab is on the GPU.
- Image export as 8/16-bit PNG, 16-bit TIFF or OpenEXR, rendered in tiles up to 16,384
  pixels a side, with a transparent background if asked.
- Command-line options for every display setting, benchmarks and screenshots
  (`mergen3d --help`).

### Development
- 258 tests, including GPU tests that render real frames on software adapters (WARP,
  lavapipe); clippy, rustfmt and cargo-deny checks in CI on Windows and Linux.
