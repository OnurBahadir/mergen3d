# Changelog

Each release closes a development phase of [PLAN.md](PLAN.md) (in Turkish). Measurements are
from the reference machine: RTX 3050 8 GB, i3-12100F, Vulkan.

## v0.2.0 (unreleased) — Phase 4: volumetric data

Phases 4a (formats and isosurfaces) and 4b (slices and 2D maps) are done; Phase 4c (volume
arithmetic, integrals, volume rendering) is under way.

### Files
- Reads and writes the VASP CHGCAR family (CHGCAR, CHG, PARCHG, AECCAR, LOCPOT, ELFCAR),
  Gaussian cube and XCrySDen XSF files with their volumetric grids, also compressed.
  Numbers are parsed in parallel: a 300³ CHGCAR (491 MB) reads in 0.40 s.
- Spin-polarized CHGCARs give a total and a magnetization field, and spin up and spin down
  made from them; non-collinear files give the total and m_x, m_y, m_z. Densities are shown
  in e/Å³ (VASP stores ρ·V), potentials in eV.
- **File → Save Volumetric Data As** writes a CHGCAR (every field), a cube file (the field
  drawn, spin channels included) or an XSF file.
- Projects keep the volumetric data in its source file, byte for byte, together with the
  isosurface settings and a second file the surfaces are colored by. A source file that is
  gone when saving is written again from the data read, as a CHGCAR, LOCPOT or ELFCAR.

### Isosurfaces
- Computed on the GPU with marching cubes: a 256³ grid in 12 ms, so the level slider
  follows the mouse. The case table resolves ambiguous faces consistently, so surfaces
  are closed; a CPU version serves as the reference in tests.
- Any number of levels, each with its own color, opacity and visibility; signed data
  (orbitals, magnetizations) draws a positive and a negative lobe. Level sliders are
  logarithmic for densities.
- Periodic grids fill the boundary, cut cleanly at its faces.
- Coloring by another field of the same file (magnetization over the total density) or by
  another file over the same box (a LOCPOT), through blue–white–red, spectrum, heat or
  gray scales, over the range of values seen on the surfaces.
- Translucent surfaces blend order-independently with polyhedra and planes; opaque ones
  take part in ambient occlusion and shadows.
- Grids too large for the GPU are stored as half floats, then thinned, while the program
  keeps every value; the status bar says how the grid is held.
- Command-line options: `--isosurface`, `--iso-field`, `--iso-opacity`, `--no-isosurfaces`,
  `--color-by`, `--color-scale`, `--color-range`; isosurfaces also appear in `--offscreen`
  renders and `--image` exports.

### Slices and 2D maps
- **Objects → Slices** cuts the data with lattice planes (h k l) at a distance from the
  origin, or with the plane through three selected atoms. Each slice is cut at the
  boundary box and drawn in the scene, unlit, colored through a linear or logarithmic
  scale, with contour lines that keep their width at any zoom; translucent slices blend
  with isosurfaces and planes without sorting.
- **Fit** chooses the scale from the values on the slice: symmetric blue–white–red for
  signed data, a logarithmic heat scale for densities spanning decades.
- The **2D MAP** tab shows a slice flat with Å axes, a color bar and its contour levels:
  zoom, pan, a readout of the position and the interpolated value under the pointer, and
  line profiles drawn with the mouse, plotted under the map and copied as text.
- **PNG…** and **Data…** export the map as an image or as a text matrix of the values.
- Slices are sampled in parallel and only when their plane, field or boundary changes:
  three slices through 2×2×2 cells of a 300³ grid (2.66 million samples) in 42 ms. Colors
  and contours change on the GPU.
- Projects keep the slices and the one shown in the 2D map.
- Command-line options: `--slice`, `--slice-atoms`, `--slice-field`, `--slice-scale`,
  `--slice-range`, `--slice-log`, `--slice-linear`, `--contours`, `--slice-opacity`,
  `--map-image`; `--tab map` and `--show slices` open the tab and the window.

### Development
- 300 tests (42 more than v0.1), with GPU tests that compare the GPU surfaces with the CPU
  reference and check tiling, cutting, blending and colors, and slice colors, contours and
  translucency. Benchmarks for large grids run with
  `--ignored`, and `cargo run --release -p mergen3d-io --example synthetic_chgcar -- 300 CHGCAR`
  writes a synthetic charge density of any size to try them.

## v0.1.0 — Phases 0–3: a fast crystal structure viewer

The first release: a fast viewer for crystal structures and molecules.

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
