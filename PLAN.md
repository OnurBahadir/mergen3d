# MERGEN3D — Development Plan

> **MERGEN3D** (Molecular & Electronic Rendering Graphics Engine): a high-performance 3D visualization and
> modeling program for crystal structures, molecules, volumetric data (electron and nuclear densities,
> orbitals) and crystal morphologies. It is named after Mergen, the god of wisdom and reason in Turkic mythology.
>
> **Status (2026-12-09):** Phases 0–5 are done and approved (5c closed Phase 5; 413 tests). v0.2.0 (Phases 4–5) was released on 2026-12-08. The v0.2 hardening round was approved and pushed to GitHub (`f2c1584`, 418 tests). **Phase 6a — Diffraction** was approved (2026-12-08, 447 tests, `f14d2db`), followed by the close-button fixes (`28f5ec6`, `f306b10`, 452 tests). **Phase 6b — Structure analysis and Wulff** was approved (2026-12-09, 489 tests, `6be52cb`; §5 "Phase 6b results"). 6a, the close buttons and 6b were pushed to GitHub on 2026-12-09 (no release). **Phase 6c — Bader, symmetry panel and robustness** was decided and then set aside at the user's request (2026-12-09: keep the computation and analysis side from growing; the decisions stay in §5 "Phase 6c decisions"). The phase order was rearranged on 2026-12-09 (§0.3, §9 item 11). **Phase 7 — Time series and animation** was decided on 2026-12-12 (§5 "Phase 7 decisions"); **7a — Trajectories and playback** was approved and committed locally (2026-12-12, 520 tests, `ac04d96`; §5 "Phase 7a results"); **7b — Video and camera keys** was decided the same day (§5 "Phase 7b decisions") and built (538 tests, §5 "Phase 7b results"), then approved and committed locally (2026-12-12, `881fd47`). **7c — Vibrational modes** was decided the same day (§5 "Phase 7c decisions") and built (566 tests, §5 "Phase 7c results"), then approved and committed locally (`ed49aae`); with 7c, Phase 7 is complete. 7a, 7b and 7c were pushed to GitHub on 2026-12-12 (no release). **Phase 8 — DFT and quantum-chemistry outputs** was set aside at the user's request the same day, before its questions were answered (§0.3). **Phase 9 — Path tracer** was decided the same day (§5 "Phase 9 decisions"); **9a — the path tracer** was built (583 tests, §5 "Phase 9a results"), then approved (`6e3e31f`). **9b — the Pastel style and SVG/PDF export of the 3D scene** was decided the same day (§5 "Phase 9b decisions") and built (597 tests, §5 "Phase 9b results"), then approved (`bf00372`); with 9b, Phase 9 is complete. 9a and 9b were pushed to GitHub on 2026-12-12 (no release). **7d — ASE trajectories** was asked for and decided the same day (§5 "Phase 7d decisions") and built on 2026-12-13 (608 tests, §5 "Phase 7d results"); it was approved the same day, committed (`67ddaac`) and pushed. The v0.3 release step was decided and built on 2026-12-13 (610 tests; §5 "Release step decisions" and "Release step results"), approved, pushed (`3230c12`) and **released as v0.3.0** the same day: the first release with a ready-made Windows program. Since 2026-12-09 the window starts empty (the demo opens with `--demo` or the Structure panel) and this plan is written in English (`1b69257`, pushed). Releases are made when the user asks, not after every phase. Phase 10a was decided and set aside on 2026-12-28; **7e — Molecular-dynamics analysis**, picked by the user instead, was decided and built on 2027-01-01 (639 tests; §5 "Phase 7e decisions" and "Phase 7e results") approved and pushed the same day (`a756855`) and **released as v0.4.0** (`1be691b`). **Phase 10a — Command palette, shortcuts and preferences** was taken up again and built on 2027-01-01 (674 tests; §5 "Phase 10a results") and approved the same day (`ac17ea3`). **Phase 8 — DFT and quantum-chemistry outputs** was decided and built the same day (709 tests; §5 "Phase 8 decisions" and "Phase 8 results") and approved the same day. · **Last updated:** 2027-01-01
>
> The overall status, what is done, what is next and what was deferred are in §0.

---

## 0. Progress summary

Finished work is struck through (~~work~~ ✔); measurements and details are in the phase results of §5. §0.1 gives the overall status, §0.2 what each phase did, §0.3 what comes next, and §0.4 every deferred item and known limit in one list. Last review: 2027-01-01 (after Phase 7e was approved).

### 0.1 Overall status

| Phase | Scope | Approved | Commit | Tests | GitHub |
|---|---|---|---|---|---|
| 0 | Skeleton and infrastructure | 2026-12-05 | `1c6dbc1` | 31 | ✔ |
| — | Visual identity (C · Instrument) | 2026-12-05 | `1c6dbc1` | — | ✔ |
| 1 | Data model and core formats | 2026-12-05 | `1c6dbc1` | 127 | ✔ |
| 2 | Structure renderer | 2026-12-05 | `1c6dbc1` | 184 | ✔ |
| 3a | Scene representations | 2026-12-05 | `1c6dbc1` | 228 | ✔ |
| 3b | Panels and files → **v0.1.0** (tag and release) | 2026-12-06 | `1c6dbc1` | 258 | ✔ |
| 4a | Volumetric formats and isosurfaces | 2026-12-06 | `90ac549` | 285 | ✔ |
| 4b | Slices and 2D map | 2026-12-06 | `606dc5c` | 300 | ✔ |
| 4c | Arithmetic, integrals, volume rendering | 2026-12-06 | `fc5b643` | 318 | ✔ |
| 5a | Editing foundations | 2026-12-07 | `7ff3639` | 354 | ✔ |
| 5b | Cell operations and doping | 2026-12-07 | `4767734` | 381 | ✔ |
| 5c | Surfaces → **v0.2.0** (tag and release) | 2026-12-08 | `1da62f7` | 413 | ✔ |
| — | v0.2 hardening round | 2026-12-08 | `f2c1584` | 418 | ✔ |
| 6a | Diffraction | 2026-12-08 | `f14d2db` | 447 | ✔ |
| — | Close buttons | 2026-12-08 | `f306b10` | 452 | ✔ |
| 6b | Structure analysis and Wulff | 2026-12-09 | `6be52cb` | 489 | ✔ |
| — | Empty start, English plan | 2026-12-09 | `1b69257` | 490 | ✔ |
| 7a | Trajectories and playback | 2026-12-12 | `ac04d96` | 520 | ✔ |
| 7b | Video and camera keys | 2026-12-12 | `881fd47` | 538 | ✔ |
| 7c | Vibrational modes | 2026-12-12 | `ed49aae` | 566 | ✔ |
| 9a | Path tracer | 2026-12-12 | `6e3e31f` | 583 | ✔ |
| 9b | Pastel and vector images | 2026-12-12 | `bf00372` | 597 | ✔ |
| 7d | ASE trajectories | 2026-12-13 | `67ddaac` | 608 | ✔ |
| — | Release step → **v0.3.0** (tag, release and Windows zip) | 2026-12-13 | `3230c12` | 610 | ✔ |
| 7e | Molecular-dynamics analysis | 2027-01-01 | `a756855` | 639 | ✔ |
| — | Release step → **v0.4.0** (tag, release and Windows zip) | 2027-01-01 | `1be691b` | 639 | ✔ |
| 10a | Command palette, shortcuts and preferences | 2027-01-01 | `ac17ea3` | 674 | — |
| 8 | DFT and quantum-chemistry files | 2027-01-01 | — | 709 | — |

- **Code:** 8 crates (`core`, `geometry`, `io`, `render`, `symmetry`, `analysis`, `pathtracer`, `app`; binary `mergen3d`), about 116,000 lines of Rust and WGSL (generated tables included). All tests pass, 18 more run with `--ignored` (timings and reference helpers); clippy (`-D warnings`), rustfmt and cargo-deny are clean.
- **CI (GitHub Actions):** rustfmt; on Windows (WARP) and Linux (lavapipe) clippy, all tests (GPU tests included) and a short offscreen benchmark (`--supercell 8 --offscreen 640x360 --benchmark 30`); cargo-deny (licenses, bans, sources). Green on `6be52cb` (2026-12-09); a separate `Advisories` job checks RustSec advisories on every push and once a week.
- **Releases:** v0.1.0 (Phases 0–3, 2026-12-06) and v0.2.0 (Phases 4–5, 2026-12-08) with source and release notes only; v0.3.0 (Phases 6, 7 and 9, 2026-12-13) with a ready-made Windows zip (`mergen3d-0.3.0-windows-x64.zip`, built by `release.yml` from the tag) as well; v0.4.0 (Phase 7e, 2027-01-01) the same way. Releases and pushes happen when the user asks.
- **Documents:** README (features, command line, measurement tables), CHANGELOG (Phases 4–5c under v0.2.0; the hardening round, 6a, 6b, the empty start, 7a–7d, 9a, 9b and the release step under v0.3.0; 7e under v0.4.0; 10a and 8 under "Unreleased"), `docs/images/` (README images), this plan.
- **Interface items with nothing behind them yet** (disabled; the tooltip says when they come): *Symmetry…* in the Utilities menu (Phase 6c, set aside; the tooltip says "a later phase"). (The *Render* button works since 9a, the command palette since 10a.)
- **§3.3 performance targets** (reference machine):

  | Operation | Target | Measured | |
  |---|---|---|---|
  | Navigating a 1M-atom scene, 1440p | ≥ 60 FPS | 69.9 FPS (3a; 1M atoms + 3.7M bonds) | ✔ |
  | Bond search, 1M atoms | < 200 ms | 120 ms | ✔ |
  | Opening a 1M-atom extXYZ | < 2 s | 182 ms to read, ≈ 0.2 s in the app | ✔ |
  | Opening a 300³ CHGCAR | < 2 s | 0.40 s | ✔ |
  | Isosurface on a 256³ grid | < 30 ms | 12.4 ms | ✔ |
  | 8K screenshot (PBR) | < 3 s | 5.3 s (8-bit PNG, 3b) | ✗ |

  The 8K target was missed. It was not noted in 3b; it is in §0.4.

### 0.2 Done

**Phase 0 — Skeleton and infrastructure** (approved 2026-12-05)
- ~~Development environment: Rust 1.100.1, Git, VS Build Tools 2022 + Windows SDK~~ ✔
- ~~Cargo workspace (`core`, `render`, `app`), rustfmt and clippy rules, CI (Windows + Linux: build, test, clippy, cargo-deny)~~ ✔
- ~~winit + wgpu + egui integration; egui_dock layout: menu, toolbar, tool strip, Style & Objects, 3D view, Output, status bar~~ ✔
- ~~Camera: orbit, pan, zoom, orthographic and perspective, views along a/b/c, smooth transitions~~ ✔
- ~~Logging with `tracing`, error handling, criterion skeleton, headless GPU tests (WARP / lavapipe)~~ ✔
- ~~1M impostor spheres: 421 FPS at 2560×1440~~ ✔

**Visual identity** (approved 2026-12-05)
- ~~C · Instrument style: graphite surfaces, cyan accent, mono headings, segmented buttons, vector tool icons, Å rulers and HUD~~ ✔

**Phase 1 — Data model and core formats** (approved 2026-12-05)
- ~~`core`: Lattice, Site (SoA), Structure, element database, command/undo infrastructure~~ ✔
- ~~`io`: reading and writing CIF, POSCAR/CONTCAR, XYZ/extXYZ, PDB, MOL/SDF; format detection; gzip/xz/bzip2/zstd; atomic writes~~ ✔
- ~~`symmetry`: space groups with moyo, expanding the asymmetric unit from CIF symmetry operations, Wyckoff positions, site symmetry~~ ✔
- ~~Corpus: 300 CIFs from COD; 300/300 space groups match spglib; 128 random crystals with proptest~~ ✔
- ~~App: File › Open, drag and drop, Save Structure As; reading and writing in the background; Output panel and site table with real data~~ ✔
- ~~Demo supercell with a separate count per axis (`--supercell 2x4x3`)~~ ✔

**Phase 2 — High-performance structure renderer** (approved 2026-12-05)
- ~~Deferred renderer: ray-traced sphere and cylinder impostors, G-buffer, two-pass GPU Hi-Z culling and indirect draw~~ ✔
- ~~Three lighting modes: Realistic (PBR, generated environment light, GTAO, PCF shadows, AgX), Classic (Phong), Stylized (toon + outline); TAA~~ ✔
- ~~Partial occupancy: pie-slice spheres (this also finished "partial occupancy display" from the Phase 3 list)~~ ✔
- ~~Styles: ball and stick, space filling, stick, wireframe; unit cell~~ ✔
- ~~Bond search: cell list, periodic boundaries, rayon; element-pair table (Allen 1987, Brese & O'Keeffe 1991) with covalent radii as the fallback~~ ✔
- ~~Boundary: fractional coordinate range and completion beyond it (bonded neighbors, whole molecules); rebuilt in the background~~ ✔
- ~~GPU picking, selection (click, Shift/Ctrl, box, Ctrl+A, Ctrl+I), hiding, info card on hover, double-click to set the rotation center~~ ✔
- ~~SDF labels (OFF / SELECTED / ALL), axis compass~~ ✔
- ~~Windows: Properties (General, Atoms, Bonds), Boundary, Bonds; Jmol and RasMol color schemes; color and radius per element~~ ✔
- ~~DPI-aware lines; command-line options (`--lighting`, `--style`, `--boundary`, `--colors`, `--show`, `--window-shot` and others)~~ ✔
- ~~1M atoms + 3.7M bonds: 71 FPS at 1440p; 184 tests; reference images, README~~ ✔

**Phase 3a — Scene representations** (approved 2026-12-05)
- ~~Order-independent transparency: weighted blended OIT, composited before TAA; clicks reach behind transparent faces~~ ✔
- ~~Polyhedra: convex hull, true face edges, center choice per element, opacity; the hover card shows CN, shape, volume, ⟨d⟩, distortion index, ⟨λ⟩~~ ✔
- ~~Thermal ellipsoids: from U_aniso or B, rotated by the symmetry operation in every copy; adjustable probability (50 % by default)~~ ✔
- ~~Vectors: extXYZ `forces`, magnetic CIF moments (with magnetic operations and time reversal), defined by hand (XYZ or a, b, c); Vectors window~~ ✔
- ~~Lattice planes (hkl), d-spacing; views along [uvw] and (hkl) in the Orientation window~~ ✔
- ~~Persistent distance, angle and dihedral measurements in the scene; the Distance/Angle/Dihedral tools (D, A, E) and the MEASURE readout work; Measurements window~~ ✔
- ~~Hydrogen bonds (D–H···A, dashed lines)~~ ✔
- ~~Lasso selection (Alt + drag); Edit › Select: element, site, Wyckoff position, symmetry equivalents~~ ✔
- ~~Speed holds at 1M atoms (77.6 FPS at 1080p, 69.9 FPS at 1440p); 228 tests; reference images, README~~ ✔

**Phase 3b — Panels and files** (approved 2026-12-06) → **v0.1**
- ~~Atoms panel: every atom in one table, virtual scrolling (1M rows), sorting by any column, filters (`Ti O1`, `#1-100`, `z>0.5`, `occ<1`), selection kept in sync, copy to the clipboard~~ ✔
- ~~Summary and Symmetry panels: formula, Z, cell, volume, density; space-group symbols, Wyckoff positions, what each operation does in space~~ ✔
- ~~Several tabs: each file or CIF block in its own tab; view, selection and hidden atoms belong to the tab; only the active tab is on the GPU (switching to a 1M-atom tab loads in ≈ 26 ms)~~ ✔
- ~~Phase overlay: placed by a translation and an axis mapping; each phase has its own visibility, style and boundary; Phase window and the Objects › Phases list~~ ✔
- ~~`.mergen` project file: one ZIP with the structure files embedded byte for byte; phases, view, camera and measurements come back; Ctrl+S~~ ✔
- ~~Image export: 8/16-bit PNG, 16-bit TIFF, EXR; tiled up to 16K; transparent background, DPI~~ ✔
- ~~Speed holds at 1M atoms with the Atoms table open (84.2 FPS); 258 tests; reference images, README~~ ✔

**Phase 4a — Formats and isosurfaces** (approved 2026-12-06; released in v0.2.0)
- ~~Reading and writing the CHGCAR family (CHGCAR, CHG, PARCHG, AECCAR, LOCPOT, ELFCAR; spin and noncollinear blocks), Gaussian cube, XSF; parallel parsing (300³ CHGCAR in 0.40 s)~~ ✔
- ~~GPU marching cubes: several levels, ± lobes, periodic tiling and clipping at the boundary, coloring by another field or another file; transparent isosurfaces through OIT, opaque ones in AO and shadows~~ ✔
- ~~Recomputing on a 256³ grid takes 12.4 ms; grids that don't fit on the GPU drop to f16, then to subsampling, as the status bar says~~ ✔
- ~~Isosurfaces window, File › Save Volumetric Data As, command-line options; offscreen rendering and `--image` draw isosurfaces~~ ✔
- ~~The volume is embedded in the project with its source file; isosurface settings and the coloring file are in the project too~~ ✔
- ~~285 tests; reference images, README, CHANGELOG~~ ✔

**Phase 4b — Slices and 2D map** (approved 2026-12-06; released in v0.2.0)
- ~~Slice plane given by (hkl) and a distance, or through three selected atoms; an unlit colored polygon in the scene, clipped by the boundary box~~ ✔
- ~~Linear or logarithmic color scale, automatic scale with Fit; contours of constant width on screen; transparent slices through OIT~~ ✔
- ~~2D MAP tab in the bottom panel: Å axes, color bar, zoom and pan, value readout, line profiles, PNG and text export~~ ✔
- ~~Slices window, slices in the project, command line (`--slice`, `--slice-atoms`, `--map-image` …), offscreen rendering~~ ✔
- ~~Three slices of a 300³ grid (2.66 million samples) in 42 ms; 300 tests; reference images, README, CHANGELOG~~ ✔

**Phase 4c — Arithmetic, integrals and volume rendering** (approved 2026-12-06; released in v0.2.0)
- ~~Volume arithmetic with a formula field (letters A, B, C…; numbers, + − × ÷ ^, parentheses, abs, sqrt, exp, log, log10, min, max); different grids in the same box through trilinear interpolation; the result is a new field in the same tab; 28 ms at 300³~~ ✔
- ~~Sphere integrals around the atoms of the cell, the selected atoms or a point; one column per field, spin up and down for spin data; five spheres at 300³ in 60–75 ms~~ ✔
- ~~Direct volume rendering by ray marching on the GPU (unlit emission–absorption); stops at opaque surfaces, mixes with transparent ones through OIT; transfer-function editor with a histogram; a 300³ grid over 2×2×2 cells at 1600×900 in 5.2 ms per frame~~ ✔
- ~~Formulas in the project (with their source files, recomputed on opening), integral and volume-rendering settings; command line; Viridis color scale~~ ✔
- ~~318 tests; reference images, README, CHANGELOG~~ ✔

**Phase 5a — Editing foundations** (approved 2026-12-07; pushed to GitHub, no release of its own)
- ~~Edit mode (Tab or EDIT DATA): gizmo (axis arrows, free square, rings), Blender shortcuts (G, R, X/Y/Z or a/b/c locks, typed numbers, snapping with Ctrl), numeric input panel~~ ✔
- ~~Add atoms (periodic table, bonded to the clicked atom or on a plane), delete, duplicate, change element; Keep symmetry switch (site level or in P1)~~ ✔
- ~~Undo and redo (200 steps, 1 GiB); Structure Data window (cell, space group, site table); an empty crystal or molecule with File › New~~ ✔
- ~~Selective dynamics editor: 3D markers, Fixed column in the Atoms table, written to POSCAR~~ ✔
- ~~The edited structure is kept losslessly in the project as a native record (project version 4); the volume grid moves with the cell~~ ✔
- ~~Dragging 1,000 atoms of a 1M-atom structure takes 6.5–7.3 ms per frame; the rebuild on release went from 0.50 s to 0.31–0.33 s; 354 tests; README, CHANGELOG~~ ✔

**Phase 5b — Cell operations and doping** (approved 2026-12-07; released in v0.2.0)
- ~~Edit › Transform… window: Cell, Strain and Doping tabs; the new cell as a dashed box in 3D; every operation can be undone or opened in a new tab~~ ✔
- ~~Supercells and transformation matrices (fractions, origin shift, presets); Niggli, standard conventional and primitive cells; a 1M-atom supercell in 35 ms~~ ✔
- ~~Strain: a percentage per axis or a Voigt tensor; the symmetry stays when it fits, the grid moves with the cell~~ ✔
- ~~Doping and vacancies: among the selection, an element or a site; by count or percentage; Random (seeded) and Spread (farthest-point spreading; 1,000 dopants in 1M atoms in 0.22 s); preview; sorting atoms by element~~ ✔
- ~~Wyckoff multiplicities of supercells relative to the standard cell; supercell symmetry from the primitive cell (18,432 atoms: 4.6 s → 10 ms); large nearly-repeating cells are not searched~~ ✔
- ~~381 tests; README, CHANGELOG~~ ✔

**Phase 5c — Surfaces** (approved 2026-12-08; released in v0.2.0)
- ~~Transform › Slab: (hkl) or (hkil), oriented unit cell (Bezout), layers or a minimum in Å, vacuum, list of terminations (top | bottom, whether the faces match), Same faces, centered or at the bottom, a′ × b′ copies, fixing the bottom N layers; stoichiometry and dipole warnings; a 1M-atom slab in ≈ 14 ms~~ ✔
- ~~Transform › Interface: the film from another tab, a ZSL match table (atoms, area, εa′, εb′, Δγ, rotation, cell counts; supercells of one match are filtered out), a 3D frame of the substrate cell; strain on the film, the substrate or both; interlayer distance and vacuum; the search takes 1–2 ms~~ ✔
- ~~Adsorb tool: top, bridge, fcc, hcp and four-fold hollow sites in 3D with class colors; hovering names the class, a click places a molecule (26 ready species or one from another tab); added atoms are marked by an `adsorbate` column, sites stay those of the bare surface; the site search on 960 surface atoms takes ≈ 15 ms~~ ✔
- ~~Select › Below Height; three items left from 5b (Reduce preview box, fields reset after Apply, labels, columns and U_aniso in the standard cell)~~ ✔
- ~~Command line (`--slab`, `--interface`, `--adsorb`, `--select-below` and their helpers); the TiO₂(110) workflow from start to end; 413 tests; README, CHANGELOG, gallery image~~ ✔

**v0.2 hardening round** (approved 2026-12-08; pushed to GitHub as `f2c1584`, no release)
- ~~Interface items never tried by hand were tried with computer use; what was found was fixed: VASP files without an extension in the Windows file dialogs and saving without an extension; the isosurface slider for densities without vacuum and the log scale of volume rendering from the lowest value; the window widening at a slider; transfer-function and profile drags starting where pressed; 2D map axis labels, the "d Å" text, keeping the size while drawing; *Through 3 atoms* with 3 atoms selected through their images; sphere and atom counts in the selection status line; the Below Height menu closing on click~~ ✔ 2D MAP buttons that seemed dead when the bottom panel grew were not a bug (an invisible Claude window at the top right of the screen). What could not be tried is in §0.4.
- ~~cargo-deny advisories in a separate `Advisories` workflow (on every push and Mondays at 06:00 UTC); serde_json 1.0.157 (RUSTSEC-2026-0649, -0650)~~ ✔
- ~~`--offscreen` applies the command line's edits: a new `command` module; the window (`Running`) and offscreen (`Headless`) call the same functions through the same `Editable` interface; TiO₂(110)+CO gives 146 atoms, 72 fixed, both ways~~ ✔
- ~~418 tests (5 more than v0.2.0); CHANGELOG "Unreleased — v0.2 hardening"~~ ✔

**Phase 6a — Diffraction** (approved 2026-12-08; `f14d2db`, pushed to GitHub on 2026-12-09)
- ~~New `mergen3d-analysis` crate: powder XRD (Cu, Mo, Co, Fe, Cr, Ag anodes or a free λ; Kα2 at half intensity with its own LP), neutrons, partial occupancy, thermal factors from the file's U_iso/B_iso/U_aniso, families and multiplicities from Laue rotations, (h k i l) on hexagonal axes; pseudo-Voigt (fixed or Caglioti); kinematic SAED (zeroth-order Laue zone, relativistic λ, camera constant); xy/xye/csv reader~~ ✔
- ~~Shared plotting module (`plot`): the same model draws on screen, to SVG, to PDF (our own writer, base-14 fonts) and to PNG (our own anti-aliased rasterizer, Hack font); the 2D map's axis code moved to `plot::axis`~~ ✔
- ~~DIFFRACTION tab in the bottom panel (POWDER, TABLE, ELECTRON); Analysis › *Powder Diffraction Pattern…* and the new *Electron Diffraction…*; computed on a background thread, again after edits; zoom, pan, peak or spot on hover, a marker on click; measured pattern overlay; Plot…, Peaks CSV…, Curve CSV…, CSV…~~ ✔
- ~~Command line: `--peaks`, `--pattern`, `--powder-plot`, `--spots`, `--saed-plot` and their settings; from the edited structure in the window and with `--offscreen`~~ ✔
- ~~Done when: 11,384 peaks in 67 reference patterns of 31 structures match pymatgen within 10⁻⁵° and 10⁻⁶ of the intensity; references in the repository, tests run without pymatgen~~ ✔
- ~~447 tests (29 more than the hardening round); README (Diffraction section, command line, three images), CHANGELOG~~ ✔

**Close buttons** (the user's request, 2026-12-08; `28f5ec6` and `f306b10`)
- ~~Every window's X turns into a red square with a white X on hover; an X on the error window; on floating windows of dock tabs dragged out, an X that puts the tabs back in the main window; on the edit panel in the 3D view, an X that leaves edit mode; 452 tests~~ ✔

**Phase 6b — Structure analysis and Wulff** (2026-12-09; approved, `6be52cb`, pushed the same day)
- ~~In `mergen3d-analysis`: `bond_valence` (R₀ per pair from Brese–O'Keeffe element parameters, cation–anion pairs within 4 Å; a charge-neutral oxidation-state guess like pymatgen's BVAnalyzer, ICSD statistics, GGA scale 1.015), `rdf` (partial and total g(r), occupancy weights, Gaussian smoothing, n(r); pairs per Å for molecules and slabs) and `wulff` (Laue expansion, half-space intersection through the dual point hull, pymatgen's measures, reading and writing energy files); bond-angle variance and ECoN on `geometry::Polyhedron`~~ ✔
- ~~Filled polygons in the plot model (`Mark::Polygon`, on screen, SVG, PDF, PNG), equal-scale drawing without axes, square file size~~ ✔
- ~~ANALYSIS tab in the bottom panel (SITES, RDF, WULFF); *Coordination & Bond Valence…*, *Radial Distribution…* and the now enabled *Crystal Shape (Wulff)…* in the Utilities menu; computed in the background and only for the view shown; site table (with Wyckoff multiplicities of the standard cell), oxidation states by hand, GII; RDF zoom and readout; a rotatable, shaded, labeled Wulff drawing and a family table; CSV, SVG, PDF, PNG~~ ✔
- ~~Command line: `--sites`, `--gga`, `--rdf`, `--rdf-plot`, `--rdf-max`, `--rdf-step`, `--rdf-sigma`, `--rdf-pairs`, `--rdf-n`, `--wulff`, `--wulff-unit`, `--wulff-plot`, `--wulff-table`; `--tab analysis`; in the window and with `--offscreen`, with timings~~ ✔
- ~~Done when: BVS and oxidation states match pymatgen in 60 COD structures (sums within 10⁻⁶; the same states for 1,250 atoms in 48 structures, 12 structures rejected by both), Wulff measures within 10⁻⁸ in 9 crystals; RDF with fcc and rock-salt shells~~ ✔
- ~~489 tests (37 more than the close buttons); README (Structure analysis section, command line, three images), CHANGELOG~~ ✔

**Empty start** (the user's request, 2026-12-09; `1b69257`, pushed)
- ~~The window opens with no structure: a "No structure" tab and a note in the 3D view (Ctrl+O, Ctrl+N); the first file opened or structure made takes that tab. The demo opens with `--demo`, with `--supercell` without a file, or from the Structure panel's *Show demo*; a file that fails to open at start leaves the empty window; 490 tests (1 more)~~ ✔

**Phase 7a — Trajectories and playback** (2026-12-12; approved, `ac04d96`, pushed)
- ~~In `mergen3d-io`: `Trajectory` (header and first frame on opening, a frame index built by one background pass, frames read with positional reads and decoded in parallel), readers for VASP XDATCAR (NPT runs with repeated headers too), LAMMPS dumps (`atom` and `custom`; scaled, unscaled and unwrapped coordinates, image flags, triclinic boxes), multi-frame XYZ/extXYZ and NEB folders (00, 01, …: CONTCAR, else POSCAR); LAMMPS data files read and written as structures; `XdatcarWriter`; ZIP64 in the project ZIP~~ ✔
- ~~LAMMPS types to elements: the dump's element column, else the masses of a data file next to it, else a dialog in the window; `--lammps-types 1=Ti,2=O`~~ ✔
- ~~Playback: a worker thread prepares frames ahead (decoding, unwrapping, steps between frames, bonds and drawing) within a memory budget; bonds found for every frame, or the first frame's bonds kept and the atoms only moved (*Keep bonds*); unwrapping from image flags, or counted frame by frame with checkpoints; trails of the selected atoms fading into the background; selection and hidden atoms kept by atom and image~~ ✔
- ~~A playback strip under the 3D view while a trajectory is shown: first/previous/play/next/last, frame and count, slider, time and step, fps, LOOP · ONCE · BOUNCE, and an options popup; Space, ← and → (Shift: 10 frames); *Open NEB Folder…* in the File menu; trajectories in the open dialog; each tab keeps its own playback~~ ✔
- ~~Projects (version 5) keep the trajectory's path, the frame shown and the playback settings, and the frame itself as a record (shown if the trajectory is gone); the trajectory is not copied~~ ✔
- ~~Command line: `--frame`, `--play`, `--fps`, `--repeat`, `--between`, `--dt`, `--unwrap`, `--keep-bonds`, `--trail`, `--lammps-types`; with `--offscreen`, `--play` measures how fast frames are prepared~~ ✔
- ~~520 tests (30 more than the empty start); README (Trajectories section, command line), CHANGELOG~~ ✔

**Phase 7b — Video and camera keys** (2026-12-12; approved, `881fd47`, pushed)
- ~~Video writers on a thread of their own: AV1 in MP4 (`rav1e`, our own MP4 writer), GIF (`gif`), a PNG sequence, and H.264 through ffmpeg when it is on the path; every frame rendered like an exported image~~ ✔
- ~~Camera keys on the playback strip (◆ KEY or `K`; diamonds on the slider: click, drag, right click), smooth views between keys, a turntable, *Camera follows the keys*; a camera animation without a trajectory (**View → Camera Animation**) with its own length and fps; each tab keeps its keys~~ ✔
- ~~*Export Video* (File menu and the strip's VIDEO…): size, frames (first, last, every n-th), format, fps, quality, a corner label, selection marks; a progress window with Stop, which keeps a valid video of the frames made~~ ✔
- ~~*Save Trajectory As…*: XDATCAR, extended XYZ or LAMMPS dump, a range and every n-th frame, unwrapped positions if asked~~ ✔
- ~~Projects keep the camera keys, the turntable and a camera animation's length and speed~~ ✔
- ~~Command line: `--video` (with `--offscreen`), `--video-codec`, `--video-size`, `--video-fps`, `--video-quality`, `--video-length`, `--frames`, `--turntable`, `--time-label`, `--save-trajectory`~~ ✔
- ~~538 tests (18 more than 7a); README (Video section, command line, benchmarks), CHANGELOG~~ ✔

**Phase 7c — Vibrational modes** (2026-12-12; approved, `ed49aae`, pushed)
- ~~In `mergen3d-io`: a small YAML reader of our own for phonopy's headers; `Phonons` for `band.yaml`, `mesh.yaml` and `qpoints.yaml` (compressed too, recognized by name or content): the primitive cell with phonopy's masses (Bohr made Å), q-points with path labels, distances or weights, every frequency read on opening, eigenvectors read one q-point at a time; `qpoints.yaml` takes its cell from `phonopy.yaml`, `phonopy_disp.yaml`, `band.yaml` or `mesh.yaml` beside it~~ ✔
- ~~In `mergen3d-core`: phonopy's modulation (mass-weighted, the phase fixed on the first largest component) in the smallest diagonal supercell commensurate with q (denominators up to 100; the nearest fraction otherwise, with a warning); the amplitude as the largest displacement in Å~~ ✔
- ~~A mode is a computed trajectory of one period (frames made when asked for, none stored), LOOP and *Keep bonds* by default; the strip reads the phase; the displacement pattern is a per-atom column, drawn as arrows 2.5 Å long that keep their length when the amplitude changes~~ ✔
- ~~The MODES tab of the bottom panel: THz, cm⁻¹ or meV; the q-point table and the bands of the one picked (imaginary as `1.503i`, degenerate sets `×n`); a settings column (largest displacement, phase, frames of a period, supercell multiples, arrows, REST CELL, file notes); a hint when the file has no eigenvectors; each tab keeps its modes~~ ✔
- ~~Projects (version 6) keep the file's path, the q-point picked, the mode shown, its settings, the frame and the playback settings, and make the mode again on opening; paths are saved absolute~~ ✔
- ~~Command line: `--mode Q:BAND`, `--mode-amplitude`, `--mode-phase`, `--mode-frames`, `--mode-supercell`; with `--offscreen`, images, `--video` and `--save-trajectory` of a mode; `--tab modes`~~ ✔
- ~~Done when: the frequencies, eigenvectors and q-points read are phonopy's; 13 modulations match phonopy's within 7·10⁻¹⁰ Å (the target was 10⁻⁶): Γ, fcc X, L and W, a third of the way to X, the hexagonal K, M and A points, cubic M and R with imaginary modes, degenerate sets, phases of 37°, 90° and 120°; a 158.5 MB `mesh.yaml` measured~~ ✔
- ~~566 tests (28 more than 7b); README (Vibrational modes section, command line, benchmarks), CHANGELOG~~ ✔

**Phase 9a — Path tracer** (2026-12-12; approved, `6e3e31f`, pushed)
- ~~A new crate, `mergen3d-pathtracer`: a binned SAH hierarchy built in parallel (16 bins, leaves of up to 8 shapes, 64-byte nodes holding both children's boxes); spheres, ellipsoids, pies, bonds, arrows and triangles; no new dependencies~~ ✔
- ~~A compute-shader path tracer: next-event estimation of a key light and the environment with multiple importance sampling, Russian roulette, a bounce limit; matte, glossy (a coat over the color), metal and rough glass on GGX; translucent faces as thin sheets~~ ✔
- ~~Light: Studio and Gradient (turning with the camera), Sky with a sun, and HDR images (`.hdr` by a reader of our own, `.exr`), importance-sampled; intensity, turn, the surroundings behind the scene~~ ✔
- ~~A denoiser of our own: five à-trous passes guided by albedo, normal and depth, the luminance weight from the variance; exposure and AgX as in the raster view~~ ✔
- ~~The toolbar's RENDER: a progressive preview in the 3D view, built in the background, traced in slices that keep frames at 26–45 ms; lines, slices, volume rendering, labels and marks drawn on top~~ ✔
- ~~The Render window (and *File → Render Image…*): light, materials per kind of object, depth of field, bounces, denoising; images in 1024-pixel tiles with margins through *Export Image*'s sizes and formats; per-element materials in Properties › Atoms~~ ✔
- ~~Projects keep the render settings; command line: `--render`, `--samples`, `--bounces`, `--environment`, `--no-denoise`, `--aperture`, `--focus`, `--show render`~~ ✔
- ~~Done when: the four time targets are met (13.8 s, 12 samples/s, 0.96 s and 11.1 samples/s, 202 s); energy kept in a white furnace for every material; 583 tests (17 more than 7c); README (Path tracing section, command line, gallery, benchmarks), CHANGELOG~~ ✔

**Phase 9b — Pastel and vector images** (2026-12-12; approved, `bf00372`, pushed)
- ~~Pastel, a second look of STYLIZED next to Toon: colors lightened toward white by a slider, no shading or shadows, outlines in a darker shade; the Style panel's LOOK row and Properties › General; projects and `--lighting pastel`, `--pastel`~~ ✔
- ~~SVG and PDF in *Export Image* and `--image scene.svg|pdf`: atoms, bonds, the cell, polyhedra, lattice planes, arrows, measurements and labels as shapes in painter's order; isosurfaces, slices and volume rendering as pictures under and over them; text as text~~ ✔
- ~~Only the visible: an id and depth picture at the image's size (up to 4096 a side) picks the shapes and clips the lines~~ ✔
- ~~Shapes follow the look: gradients from CPU ports of the view's lighting (Realistic, Classic), stepped tones (Toon), flat fills with darker lines (Pastel)~~ ✔
- ~~Done when: the demo under 2 s (0.1 s SVG, 0.2 s PDF) and a million atoms under 10 s (0.5 s SVG, 0.8 s PDF); SVG parses as XML, PDF cross-references hold with compressed content, the visible set is the ids', painter's order, text as text, surface pictures under and over; 597 tests (14 more than 9a); README (Display, Exporting images, command line, gallery, benchmarks), CHANGELOG~~ ✔

**Phase 7d — ASE trajectories** (2026-12-13; approved, `67ddaac`, pushed)
- ~~ASE's `.traj` (ULM) read in `mergen3d-io`: the offsets table gives every frame at once; repeated headers checked in the background; float32/int32, big-endian, `AFFormat`, compressed; a zero cell is none; `FixAtoms` and `FixCartesian` as selective dynamics; a JSON reader of our own~~ ✔
- ~~The energy of each frame (`.traj`, extXYZ `energy=`) in the strip and the video's corner label; ASE's MD time step fills in Δt and numbers the steps~~ ✔
- ~~`.traj` written by *Save Trajectory As* and `--save-trajectory`, laid out as ASE writes it (ASE reads it back and appends to it); a one-frame `.traj` opens as a structure~~ ✔
- ~~Done when: every frame of the user's file reads as ASE reads it, bit for bit; ASE reads back what is written; made-up files cover the variants; 608 tests; README (Trajectories, command line, benchmarks), CHANGELOG~~ ✔

**Phase 7e — Molecular-dynamics analysis** (2027-01-01; approved, `a756855`)
- ~~The MD view of the Analysis tab: energies, temperature, bond lengths and measurements against time over one axis, averages over a range of frames; mean squared displacement with the diffusion coefficient; the radial distribution averaged over the run; CSV, SVG, PDF, PNG and the command line~~ ✔
- ~~Velocities and masses read from ASE trajectories, extended XYZ and LAMMPS dumps~~ ✔
- ~~Frames of runs with many small frames found quickly (65 s → 0.1 s for 100,000); atoms at the cell's faces no longer vanish and come back while a run plays~~ ✔
- ~~Done when: a real run gives what an independent script computes; 639 tests; README, CHANGELOG~~ ✔

**Phase 10a — Command palette, shortcuts and preferences** (2027-01-01; approved)
- ~~One table of every command (126), read by the menus, toolbar, tooltips, shortcuts and palette~~ ✔
- ~~The command palette (`Ctrl+K`, the *Run command…* field): commands, open tabs, recent files and selections of the open structure; what cannot run says why~~ ✔
- ~~*Edit → Preferences…* (`Ctrl+,`): interface size, what is remembered, the look of new structures, and a shortcut editor that asks before moving a key from one command to another~~ ✔
- ~~Remembered between runs: recent files and the last folder, the window's place and size, the panels, the rulers; one JSON file, `--settings FILE`, `--no-settings`~~ ✔
- ~~674 tests (35 more than 7e); README (Command palette, Preferences, Keys), CHANGELOG~~ ✔

**Phase 8 — DFT and quantum-chemistry files** (2027-01-01; approved)
- ~~Outputs of VASP (vasprun.xml, OUTCAR), Quantum ESPRESSO, CASTEP, FHI-aims, Gaussian and ORCA: structure, energy, forces, stress, moments, modes; recognized by their contents, cut-short files too~~ ✔
- ~~The CALCULATION tab: what was calculated, how it ended, a table and a plot of the steps, a click goes to a step; steps play on the timeline, modes move in the MODES tab (molecules too)~~ ✔
- ~~Inputs of `pw.x`, CASTEP, FHI-aims, Gaussian and ORCA read, and written with the rest of the file kept~~ ✔
- ~~Done when: every format has tests with real files; 51 outputs compared with ASE and cclib, 52 inputs with ASE, the real densities with an independent reading; 709 tests; README, CHANGELOG~~ ✔

### 0.3 Next

**Now: Phase 10a — command palette, shortcuts and preferences — was approved on 2027-01-01** and committed locally (`ac17ea3`, 674 tests; §5 "Phase 10a results"). **Phase 8 (DFT and quantum-chemistry outputs)**, asked for the same day, was decided and built on 2027-01-01 (709 tests; §5 "Phase 8 results") and approved the same day; then the phonon phase discussed on 2027-01-01 (thermodynamics, density of states, bands), its scope still open. Phase 7e — molecular-dynamics analysis — was approved on 2027-01-01 and pushed (`a756855`, 639 tests; §5 "Phase 7e results"); v0.4.0 was released with it the same day (`1be691b`), by the steps of v0.3.0. Before it, v0.3.0 was released on 2026-12-13 (`3230c12`, 610 tests; §5 "Release step decisions" and "Release step results"), the first release with a ready-made Windows program. Next in the phase order is Phase 10 (v1.0), started only when the user asks; the Linux package was put off (§0.4). Phase 7d — ASE trajectories (`.traj` read and written, the energy of each frame in the strip), asked for after Phase 9, was approved on 2026-12-13 and pushed (`67ddaac`, 608 tests; §5 "Phase 7d decisions" and "Phase 7d results"). Phase 9 is complete: 9a, the path tracer, and 9b, the Pastel style and SVG/PDF export, were approved and pushed (`6e3e31f`, `bf00372`; §5 "Phase 9a results" and "Phase 9b results"). Phase 7 is complete: 7a, 7b and 7c were approved and pushed (`ac04d96`, `881fd47`, `ed49aae`; §5 "Phase 7a results" to "Phase 7c results"). Phase 8 is below, set aside (2026-12-12). Phase 6c is below, set aside (2026-12-09). Phase 6b was approved (what it did is in §0.2, details in §5 "Phase 6b results").

**Left open from Phase 4** — closed with Phase 8's real files (2027-01-01)
- ~~Trying real VASP outputs and comparing them (CHGCAR, LOCPOT, ELFCAR; spin-polarized and non-collinear)~~ ✔ five files (§5 "Phase 8 results"). No real PARCHG was among them; it has the CHGCAR's format.

**Phase 6c — Bader, symmetry panel and robustness** (decided 2026-12-09, §5 "Phase 6c decisions") — **set aside for now** (2026-12-09, the user's request: keep the computation and analysis side from growing). If it is taken up again, it continues from the list below and the decisions in §5; how to validate Bader (there is no `bader` on Windows) is asked again then.
- `bader` in `mergen3d-analysis`: near-grid method, a separate reference field, vacuum, non-nuclear attractors; valence from POTCAR's ZVAL or by hand
- ANALYSIS › BADER: table, CSV, coloring by charge, region surfaces of the selected atoms; a Bader item in the Utilities menu
- SYMMETRY tab: tolerances (Å, °), searching again, equivalent atoms, standardization; tolerances kept per structure and in the project; a cancelable background search (20,000 atoms, `TooSlow`); the O(n²) of assigning a space group to a large P1 structure; Utilities › *Symmetry…* enabled
- Magnetic space groups and moments that break site symmetry; layer groups for slabs
- Memory guard (estimate, ≈ 60 % of free RAM); keeping selections and hidden atoms; a BVS guess for the slab dipole
- Command line: `--bader`, `--bader-reference`, `--valence`, `--symprec`, `--angle-tolerance`, `--tab symmetry`
- Done when: Bader charges match the `bader` program on synthetic CHGCARs; magnetic and layer groups match spglib; tests, README, CHANGELOG

**Phase order (2026-12-09, the user's decision; on 2026-12-12 Phase 8 was set aside and Phase 9 started):** Phase 7 time series → Phase 8 DFT and quantum-chemistry outputs (lean) → Phase 9 path tracer → release step (v0.3 with ready-made binaries) → Phase 10 polish and v1.0. In the old numbering: animation (old Phase 8) became Phase 7; DFT outputs (old Phase 7) were made lean and became Phase 8. MO computation, spectra, the molecule builder and the crystallography readers moved to the optional list; installer packages moved from Phase 10 to the release step. Each phase's decisions are asked before it starts.

**Phase 7 — Time series and animation** (decided 2026-12-12: 7a trajectories, playback, unwrapping, trails, NEB; 7b video and camera keyframes; 7c vibrational modes; all three built)
- ~~Trajectories streamed from disk: XDATCAR, LAMMPS (data/dump), multi-frame extXYZ; frame index and positional reads (no memory mapping, §3.2); PBC unwrapping, trails~~ ✔ 7a
- ~~Timeline, playback, interpolation; NEB (VASP image folders)~~ ✔ 7a
- ~~Phonon and vibrational modes: amplitude and phase animation and displacement arrows from phonopy (band.yaml, mesh.yaml, qpoints.yaml)~~ ✔ 7c; OUTCAR, vasprun.xml, Gaussian and ORCA frequencies joined with Phase 8
- ~~Camera keyframes; video (PNG sequence, GIF, AV1; H.264 when ffmpeg is present); writing a whole trajectory (XDATCAR, extXYZ, LAMMPS dump)~~ ✔ 7b (H.265 and WebM were not added)
- ~~Trajectories in the project need ZIP64 (see §0.4)~~ ✔ 7a
- ~~7d (decided 2026-12-12, after Phase 9): ASE's `.traj` read and written (*Save Trajectory As*, `--save-trajectory`); the energy of each frame (`.traj`, extXYZ `energy=`) in the strip; ASE's MD time step filled in as Δt~~ ✔ 7d
- ~~7e (decided 2027-01-01, after 10a was set aside; asked for by the user from a list of possible calculations): analysis of molecular-dynamics runs — energy, temperature, distances and angles against time, mean squared displacement, the radial distribution averaged over the run (§5 "Phase 7e decisions")~~ ✔ 7e
- *Done when:* a 1M-atom trajectory with thousands of frames plays smoothly and exports to video — measured on 24 frames of 1M atoms (§5 "Phase 7b results"); 7b was approved with these measurements

**Phase 8 — DFT and quantum-chemistry outputs (lean)** — built and approved on 2027-01-01 (§0.2, §5 "Phase 8 results"). Left out (on the optional list): computing MOs and electron densities, IR/Raman spectra, the molecule builder and UFF, Molden, .fchk, mmCIF, SHELX, .vesta; band structures and densities of states go to the phonon phase's talk.

**Phase 9 — Path tracer and advanced stylized rendering** (now; decided 2026-12-12: 9a the path tracer, 9b stylized styles and vector export)
- ~~9a: BVH (SAH, parallel build), compute-shader path tracer, materials (matte, glossy, metal, glass), environments and HDRI, depth of field~~ ✔ 9a
- ~~9a: progressive preview in the 3D view (the toolbar's *Render*), a Render window with tiled final renders, a denoiser of our own~~ ✔ 9a
- ~~9b: the Pastel style (a sub-style of STYLIZED next to Toon); SVG/PDF export of the 3D scene through *Export Image* (decided 2026-12-12: of four styles shown as mock-ups, Goodsell illustration, line art, sketch and pastel, only pastel was taken; the other three are on the optional list)~~ ✔ 9b
- *Done when:* paper- and cover-quality images; the time targets are in §5 "Phase 9 decisions" and "Phase 9b decisions"

**Release step — v0.3 with ready-made binaries** (moved up from Phase 10; 2026-12-13, released as v0.3.0, `3230c12`)
- ~~The v0.3 release and tag, with what has been pushed to GitHub by then; the release still happens when the user asks~~ ✔
- ~~A Windows zip built by GitHub Actions and attached to a draft release (`mergen3d.exe` without a console, `mergen3d-cli.exe` with one; an icon); an installation section in the README~~ ✔ The Linux package is put off (2026-12-13).
- ~~*Done when:* the program downloaded from the release page opens on Windows without installation~~ ✔

**Phase 10 — Polish → v1.0**
- ~~Command palette, shortcut editor, preferences~~ ✔ 10a (set aside on 2026-12-28, asked for again and approved on 2027-01-01)
- User guide, example gallery
- Profiling with Tracy, memory optimization; the deferred items marked "Phase 10" in §0.4; trying the mouse interactions never tried by hand all at once (§0.4)
- Full installers if wanted (Windows MSI, Linux AppImage) and a macOS trial
- *Done when:* the v1.0 release

**Optional (only when asked; per the 2026-12-09 decision to keep the computation and analysis side from growing)**
- Phase 6c: Bader, symmetry panel (tolerances, magnetic and layer groups), memory guard, keeping selections, BVS for the slab dipole (decisions in §5)
- Computing MOs and electron densities on the GPU (Molden, .fchk), IR/Raman spectra
- Molecule builder and UFF
- mmCIF, SHELX .res/.ins, .vesta import
- Python API; further MD analyses (vibrational spectra from velocities, clusters, CNA, Voronoi); opening directly from COD and the Materials Project
- More drawing styles: Goodsell illustration, line art, sketch (pencil) (shown as mock-ups in 9b, 2026-12-12, and not taken)
- Out of scope: biomolecular representations (ribbons), a computation engine

### 0.4 Deferred items and known limits

Collected from the notes of every phase. The phase it came from is in brackets, the suggested place right of the arrow. Items marked "deliberate" stay this way by decision.

**Symmetry**
- [1, 5b] No symmetry search above 20,000 atoms (`ANALYSIS_LIMIT`); large nearly-repeating cells (supercells with a few defects; from ≈ 2,500 atoms in rutile with one vacancy) are skipped by a cost estimate (`TooSlow`) → Phase 6c, set aside (a cancelable background search was decided)
- [5a] Assigning a space group to a large P1 structure is O(n²) (while orbits are merged) → Phase 6c, set aside
- [3a] Whether a magnetic moment fits the site symmetry is not checked → Phase 6c, set aside (decided together with magnetic space groups)
- [5a] Cell parameters are not forced to the crystal system, only warned about (deliberate)

**Editing and cell operations**
- [5a] The rebuild on release takes 0.31–0.33 s at 1M atoms (target 0.3 s); refreshing bonds locally around the edited atoms was not done in 5b → Phase 10
- [5a] While dragging: an atom crossing the cell boundary shows with its image on the other face; in large structures bonds are drawn stretched and fixed-atom markers don't follow the atoms (fixed on release) → Phase 10
- [5a] Going down to P1 splits sites with U_aniso into `label_k` per copy; changing an element freely drops U_iso → Phase 10
- [5a] Tab doesn't toggle edit mode while a text field has focus (egui moves the focus; deliberate)
- ~~[5b] Columns, U_aniso and labels in standard cells; the Reduce preview box; fields reset after Apply~~ ✔ done in 5c
- [5c] Adsorption only on the top face and one at a time: no coverage (all equivalent sites at once, ½ ML…) and no bottom face; the site search handles at most 1,000 surface atoms → Phase 10 (or earlier if wanted)
- [5c] The dipole is computed only when every site has an oxidation state; otherwise the window says so. The BVS guess arrived in 6b (ANALYSIS › SITES) but the Slab window doesn't use it yet → Phase 6c, set aside
- [5c] Both sides of a heterostructure must be slabs already (the a–b face is taken; deliberate); no scan of the lateral shift between film and substrate → if wanted
- ~~[5c] Command-line edits apply only in the window; `--offscreen` draws the file as read~~ ✔ solved in the v0.2 hardening round through the shared editing path
- [5b] Spread with many dopants is O(k · cell) (6,161 vacancies among 205,379 Ti in ≈ 0.9 s); the nearest image is approximate in very skewed cells → Phase 10
- [5b] No partial occupancy (SQS, virtual crystal) and no configuration counting (deliberate; later if wanted)

**Analysis**
- [6b] The BVS shown follows pymatgen's pair rule: elements on the electronegative list such as Si, B, C, P also give valence to neighboring cations (Si 4.29 in faujasite; 4.97 with Si–O alone). Deliberate (to match pymatgen); if wanted, the total shown can come from anion-forming neighbors only
- [6b] R₀ comes only from element parameters; tabulated pair values are not used (Si–O 1.700 Å, 1.624 Å in the table; deliberate, like pymatgen)
- [6b] No oxidation-state guess for structures whose partial occupancies allow no integer charge-neutral assignment (faujasite-Na; 12 structures in the test, pymatgen rejects them too); states can be given by hand
- [6b] Wulff only for crystals and only in the bottom panel (no object in 3D, by decision); no surface-energy database; families that don't close give an error

**Display and scene**
- [3b] No bond search between phases → Phase 10 (5c's heterostructure makes one structure, so it doesn't need it)
- [3b] Per-atom columns (forces, moments) come from the first phase only → Phase 10
- [3b] No memory limit for very large boundaries (the window went "not responding" while building 6M atoms; meant for Phase 4, not done) → Phase 6c, set aside (a limit from free memory was decided)
- [3a] In ellipsoid mode, a small fixed-radius sphere option for H atoms with U_iso only → Phase 10
- [2] Selection and hidden atoms reset when the boundary or the bond rules change → Phase 6c, set aside (keeping the same atoms was decided)
- [2] The selection counts spheres, not atoms (kept by the user's decision); the unit-cell frame only in the 0–1 cell; the RasMol scheme has 28 elements (deliberate)

**Files and export**
- [3b] 8K image export takes 5.3 s (§3.3 target < 3 s; 16K 18.4 s) → Phase 9 (when tiled rendering is revisited with the path tracer)
- ~~[4a] The project ZIP doesn't use ZIP64; one embedded file is at most 4 GiB (≈ a 470³ spin-polarized CHGCAR) → Phase 7 (time series)~~ ✔ ZIP64 in 7a
- ~~[7a] Writing a whole trajectory (XDATCAR, extXYZ, LAMMPS dump) is not in the interface yet; *Save Structure As* writes the frame shown → 7b, with video export~~ ✔ *Save Trajectory As…* in 7b
- [7b] `--video` runs only with `--offscreen` (as `--image` does), and there the video has the trajectory and a turntable but no camera keys (as decided); in the window videos are made from *Export Video*
- [7b] Only H.264 goes through ffmpeg (no H.265), and MP4 is the only container (no WebM) → if wanted
- [7c] Supercells are diagonal only: a q like (1/3, 1/3, 0) needs 3×3×1 cells, where a non-diagonal supercell would need fewer; a q whose denominators pass 100 is rounded to the nearest fraction, with a note → non-diagonal supercells if wanted
- [7c] `phonopy.yaml` and `phonopy_disp.yaml` are read only as the structure of a `qpoints.yaml`, not opened on their own as structures; `FORCE_CONSTANTS`, `band.hdf5` and `mesh.hdf5` are not read (phonopy writes YAML when asked) → if wanted
- [7c] Degenerate bands are shown one at a time, as phonopy's eigensolver gives them; no mixing within a degenerate set (as decided)
- [1] A license exception for `libbz2-rs-sys` in `deny.toml` because of `.bz2` (deliberate; `.bz2` can be dropped if wanted)
- [1] POSCAR refuses to write partial occupancy (deliberate)

**Trajectories (7a)**
- [7a] A trajectory's facts (space group, sites, summary) are those of its first frame; only the cell readout follows the frame shown (a symmetry search per frame would be heavy) → if wanted
- [7a] *Keep bonds* is meant for solids: frames are drawn continuous to the first frame by the shortest displacement, so an atom that moves more than half a cell keeps the first frame's bonds, stretched (deliberate; off by default)
- [7a] Time is the file's step (LAMMPS timestep, XDATCAR configuration, NEB image; else the frame) × Δt; the extXYZ `time=` key is not read → Phase 10b (the time step of MD outputs is read since Phase 8)
- [7a] The first frame's step shows in the strip only after the frame is shown again (it comes from opening, not from the worker) → Phase 10
- [7a] 1M atoms play at 3.6 frames/s with bonds found every frame and at 14–16 frames/s with *Keep bonds*; reading is not the limit (30 ms a frame), bonds and the drawing are. "Smoothly" (the Phase 7 done criterion) is judged with 7b's measurements; a binary cache was not needed
- [7b] A 1M-atom trajectory of thousands of frames was not written (about 38 GB per 1,000 frames as XDATCAR); the done criterion rests on 24 frames: 14–16 frames/s shown with *Keep bonds*, a 1080p AV1 video at 0.78 s a frame (2,000 frames ≈ 26 min) → the user's judgment at 7b's approval
- [7b] A video frame of a large scene is mostly encoding at small sizes and mostly rendering plus encoding at 1080p (1M atoms: 284 ms of 779 ms is rendering); rav1e's fastest preset is used, so files are about 40 % larger than at preset 8 → a slower, smaller preset can be offered if wanted

**Settings and shortcuts (10a)**
- [10a] The axis locks used while atoms are moved or turned (X Y Z, A B C) and the digits typed then are fixed (deliberate)
- [10a] Two windows open at once: each writes only the sections it changed, and for the same section the one written last wins (deliberate)
- [10a] On Wayland the system does not tell a window where it lies, so only its size comes back
- [10a] In a small window, or at a large interface size, the dock library keeps every panel at least 175 points wide and high, and the panels stay so when the window grows again → if it bothers

**Not validated or not tried by hand**
- [10a] The settings were tried with `--settings FILE`; the usual file in `%APPDATA%\MERGEN3D` has unit tests for its path, but was not written by hand here (programs started from the development tool get a private copy of that folder) → closed when the user starts the program
- ~~[4a–4c] Trying real VASP files and comparing them visually → Phase 8~~ ✔
- [8] The camera frames the atoms, not the cell: a primitive cell or a slab with much vacuum can run out of the view → offered on its own
- [8] Files not read: outputs of Quantum ESPRESSO programs other than `pw.x`, CASTEP's `.phonon`, FHI-aims' vibrations, ORCA's `.hess`; coordinates an ORCA input takes from another file
- [4a] Trying a grid of more than 268 million points in the app (such a text file is over 5 GB)
- ~~[3a–5c] Interface items never tried by hand (Select menus, Phase window, ADD PHASE…, Save Project, Other file…, Save Volumetric Data As, sliders, 2D MAP, transfer function, Below Height, Interface Apply, Same faces / At bottom)~~ ✔ tried in the v0.2 hardening round, the bugs found were fixed (§0.2)
- [3a–4b] What computer use could not try: lasso with Alt and adding to the selection with Shift (3a), panning the 2D map with the right or middle button and what Copy profile writes to the clipboard (4b). Closed if the user tries them → if wanted, otherwise Phase 10
- [7a] Not tried by hand in the window: the *Open NEB Folder…* dialog (a NEB folder was opened from the command line), *Steps between frames* (unit tests only), dragging the slider, the first/last buttons and Shift+← → (modifiers don't reach the app through computer use) → if the user tries them, otherwise Phase 10
- [2026-12-09] Opening a file from the empty start (it should take the "No structure" tab) was checked by reading the code only, not by hand → when the user next opens a file
- [7c] Opening a mode of the fcc primitive cell's supercells logs moyo's warning that some operations of the primitive cell were left out (the symmetry of a supercell of a primitive cell; seen before 7c with other supercells too); the space group found is right → Phase 10, with the symmetry search's messages
- [7c] Not tried by hand in the window: dragging the phase and frame fields (typed values were tried), *Export Video* of a mode from the window (the command line made one), a mode in a second tab while the first plays → if the user tries them, otherwise Phase 10
- [7b] Not tried at all: H.264 through ffmpeg (ffmpeg is not on the reference machine's path; the choice is greyed out there). Not tried by hand in the window: the PNG sequence (tried from the command line), *Selection marks*, saving and opening the camera keys in a project (a unit test round-trips them) → if the user tries them, otherwise Phase 10

**Infrastructure**
- [0] There are criterion benchmarks (`core`: bonds, demo_scene; `io`: formats) but CI doesn't track regressions; CI only runs a short offscreen benchmark → Phase 10
- [2] GPU tests check pixels, but the `docs/images/` images are not compared automatically → Phase 10
- ~~[1] cargo-deny's advisories check runs neither locally nor in CI~~ ✔ added as a separate workflow in the v0.2 hardening round
- [v0.3] Only a Windows zip is released: the Linux package (a tar.gz built on Ubuntu 22.04) was put off, as this machine has no WSL or Docker to try it on; no macOS; the program is not signed → Phase 10, or when a Linux machine is at hand

---

## 1. Goal: differences from VESTA

| Area | VESTA | This program |
|---|---|---|
| Scale | Slows down at thousands of atoms | **~1 million atoms at 60 FPS** (GPU impostors + GPU-driven culling) |
| Visual quality | Classic OpenGL shading | PBR + ambient occlusion + shadows, a **path tracer** (in the spirit of Blender Cycles), stylized modes |
| Modeling | Limited editing through tables | **Full structure builder**: gizmo, slabs, heterostructures, adsorption, undo/redo (a molecule builder is optional) |
| Time series | None | MD trajectories, phonon and vibrational modes, NEB, video export |
| Quantum chemistry | Cube files only | Gaussian and ORCA geometries, energies and frequencies (Phase 8); computing **MOs on the GPU** and IR/Raman spectra are optional |
| Analysis | Basic | Symmetry, powder XRD/neutron/SAED diffraction, Wulff morphology, BVS/distortion/RDF |

---

## 2. Settled decisions

| Topic | Decision |
|---|---|
| Language | Rust (stable, edition 2024) |
| Rendering | **wgpu** (Vulkan + DX12); we write the renderer ourselves |
| Interface | **egui** (+ egui_dock); integrated directly on winit (we fully control the render loop). Plots through our own drawing module (on the egui painter; Phase 6 decision, §5) |
| Platforms | Windows, Linux |
| Scale target | ~1 million atoms at 60 FPS |
| Field | Crystals and materials + molecular chemistry |
| Editing | Full structure builder |
| Analysis | Symmetry, diffraction simulation, morphology (Wulff), geometry and coordination |
| Volumetric data *(my decision)* | GPU isosurfaces, slices and 2D maps, volume arithmetic, direct volume rendering |
| Render modes | Real-time PBR, path tracer, stylized modes |
| Animation | Full support |
| Export | High-resolution images, vector (SVG/PDF), video |
| Formats | Core crystal and molecule formats, DFT and volumetric, quantum chemistry, MD + compatibility (all) |
| Scripting | None for now; the architecture stays ready for Python or CLI later |
| License | MIT OR Apache-2.0 (dual license) |
| Interface language | English (this plan too, since 2026-12-09) |
| Developer profile | Advanced Rust: advanced patterns welcome, explanations short |

### 2.1 Technical decisions I made (open to objection)

- **Minimum hardware:** a GPU with Vulkan 1.2 or DX12 (~2016 onward, Intel/AMD integrated included). No OpenGL fallback, because we rely on compute shaders. Hardware ray tracing (RT cores) may be added later as an optional accelerator.
- **Numerical precision:** crystallography and geometry in `f64`, the GPU side in `f32`. Camera-relative coordinates go to the GPU to avoid jitter in large boxes.
- **Headless core:** the computation and data libraries are fully independent of the interface. Adding Python or a CLI later is only a thin layer.
- **Undo/redo from the start:** every change to the data model goes through command objects. The infrastructure was built in Phase 1 and opened to the user in Phase 5.
- **Project file:** our own `.mergen` format: a standard ZIP (deflate) container with a JSON manifest (`project.json`) and embedded structure files (built in Phase 3b). Volumes with their source files (Phase 4a) and edited structures as a lossless JSON record (Phase 5a, project version 4) were added; a trajectory is kept by its path, the frame shown and the playback settings, not copied (Phase 7a, project version 5); since 7a the container writes ZIP64 when an entry or the archive passes 4 GiB. Importing VESTA `.vesta` files is optional.
- **Default look:** defaults familiar to VESTA users (CPK/Jmol colors; Shannon ionic, Cordero covalent, Alvarez vdW radii). All editable by the user.
- **Video:** royalty-free AV1 (rav1e) and GIF built in, so there are no patent issues. H.264/H.265 is offered when ffmpeg is on the system.
- **Start:** the window opens empty (since 2026-12-09); the SrTiO₃ demo supercell is for benchmarks and tests (`--demo`, `--supercell` without a file) and the Structure panel's *Show demo*.

### 2.2 System requirements

**Minimum:** a GPU with Vulkan 1.2 or DirectX 12 and a current driver; 8 GB RAM (16 GB+ recommended for large volumes and trajectories); 64-bit Windows 10/11 or Linux.

| Vendor | Supported GPUs | Hardware ray tracing (later, optional) |
|---|---|---|
| NVIDIA | GeForce GTX 900 (Maxwell, 2014) and later: GTX 10/16, RTX 20/30/40/50 | RTX 20 series and later |
| AMD | Radeon RX 400/500 (Polaris, 2016), Vega, RX 5000 and later; Ryzen integrated graphics | RX 6000 (RDNA 2) and later |
| Intel | 6th-gen Core (Skylake, 2015) and later integrated graphics; Arc A/B series | Arc series |

- Older cards (NVIDIA GTX 600/700, AMD HD 7000 / R9 200-300) technically support Vulkan/DX12 but have old drivers; they may work, without guarantee.
- On Linux the same hardware is supported with current Mesa (AMD/Intel) or NVIDIA's own driver.
- In virtual machines without a GPU the program opens with software rendering but runs slowly.

---

## 3. Architecture

### 3.1 Cargo workspace

```
crates/
  core/        Data model: Lattice, Site (SoA), Structure, Volume; element database; bond search (bonds) and the
               display model (display); editing and undo (edit, build), cell operations (cell), doping (doping),
               volume formulas (formula), demo supercell
  symmetry/    moyo wrapper: space groups, Wyckoff positions, site symmetry, space-group tables, standard cells and
               Niggli, the pure-translation pre-step for supercells (translations)
  io/          Format readers and writers (CIF, POSCAR, XYZ, PDB, MOL/SDF, CHGCAR family, cube, XSF), format detection,
               compression, ZIP
  geometry/    Convex hulls, polyhedra, thermal ellipsoids, hydrogen bonds, measurements, planes and slices,
               CPU isosurfaces (the reference for the GPU's)
  render/      wgpu renderer: impostors, deferred PBR, OIT, Hi-Z culling, picking, isosurfaces, slices, volume
               rendering, SDF labels, offscreen and tiled rendering
  analysis/    Diffraction (XRD, neutrons, SAED), bond valence, RDF, Wulff (Phase 6)
  app/         egui application (binary `mergen3d`): panels, windows, gizmo, project file, image export, plots,
               command line

Planned:
  pathtracer/  (Phase 9) BVH, compute-shader path tracer, denoiser
  qchem/       (optional) Gaussian basis functions, MO and density grids, spectra
```

Crates are added when their phase starts; package names are `mergen3d-*`. From the first plan, not opened: `volume` (the volume data model and formulas are in `core`, isosurface and slice geometry in `geometry`, reading and writing in `io`) and `export` (image export is in `app::export`; it may become its own crate when video and vector output arrive). Bond search lives in `core` with the display model rather than in `geometry`.

Data flow: `file → io → core::Structure → geometry (bonds, polyhedra) → render scene (GPU buffers) → egui view`

### 3.2 Performance design

- **Impostor rendering:** each atom is one record (position, radius, color, flags: 20 bytes; the vertex shader reads a storage buffer, there is no instance buffer). A camera-facing quad is drawn, the fragment shader intersects the ray with the sphere and writes the correct depth. Bonds are ray–cylinder impostors. 1M atoms need no triangle meshes.
- **GPU-driven culling:** a compute shader culls what is outside the view, followed by indirect draws. Large boxes are culled in spatial blocks.
- **Deferred shading:** a G-buffer (normal, albedo, roughness/metallic, object ID) is produced; lighting, GTAO, shadows and outlines are computed in screen space, so their cost doesn't depend on the atom count.
- **Parallel CPU:** file parsing, O(N) cell-list bond search, convex hulls and analyses run in parallel with rayon.
- **Reading trajectories (Phase 7a):** frames are read from disk one by one with positional reads (`seek_read` / `read_exact_at`) after a background pass has found where each lies, and their atom lines are decoded in parallel. Memory mapping (`memmap2`) was decided but not used: mapping a file needs `unsafe`, which the workspace forbids (changed while building, 2026-12-12); copying a frame's bytes costs little next to parsing them. Compressed trajectories are decompressed into memory once. Other files are read at once and parsed in parallel with rayon (a 300³ CHGCAR in 0.40 s).
- **Rendering on demand:** the GPU stays idle while the scene doesn't change. When idle, progressive effects (path-tracer accumulation) take over.

### 3.3 Performance targets

| Operation | Target |
|---|---|
| Navigating a 1M-atom scene | ≥ 60 FPS at 1440p |
| Bond search, 1M atoms | < 200 ms |
| Opening a 1M-atom extXYZ | < 2 s |
| Opening a 300³ CHGCAR (~500 MB of text) | < 2 s |
| Recomputing an isosurface on a 256³ grid | < 30 ms (live with the slider) |
| 8K screenshot (PBR) | < 3 s |

**Reference (measurement) machine:** NVIDIA GeForce RTX 3050 8 GB (Vulkan 1.4, DX12 feature level 12_2), Intel Core i3-12100F (4 cores / 8 threads), 16 GB RAM, NVMe SSD, a 1080p 144 Hz display. The GPU is mid-range; the 4-core CPU is a little below mid-range. So CPU targets met on this machine are met comfortably on most machines. The 1440p target is measured with offscreen rendering.

### 3.4 Main dependencies

In use (`Cargo.toml`, 2026-12-09):

| Area | Crates |
|---|---|
| GPU / window | `wgpu` 30, `winit` 0.30; `naga` (tests only, shader validation) |
| Interface | `egui` 0.38, `egui-wgpu`, `egui-winit`, `egui_dock`, `rfd`; `ab_glyph`, `epaint_default_fonts` for labels |
| Math / parallelism | `glam` (f32 + f64), `rayon`, `bytemuck`, `half` |
| Symmetry | `moyo` (pure Rust, spglib equivalent), `nalgebra` (data exchange with moyo) |
| Files | `flate2`, `bzip2` (pure-Rust `libbz2-rs-sys`), `lzma-rust2`, `ruzstd`, `crc32fast` (ZIP), `serde_json` |
| Export | `png`, `tiff`, `exr`; `image` (only `--screenshot` and `--window-shot`) |
| Infrastructure | `anyhow`, `thiserror`, `tracing`, `tracing-subscriber`, `pollster` |
| Tests / measurement | `criterion`, `proptest`, `cargo-deny` (CI) |

Planned (each asked about before it is added):

| Area | Candidate | Phase |
|---|---|---|
| Trajectories | `memmap2` | 7 |
| Video | `rav1e`, `gif` | 7 |
| Denoiser | ~~`oidn` (Intel Open Image Denoise)~~ our own à-trous filter in WGSL (2026-12-12, the user's decision) | 9 |
| Vector output of the 3D scene | our own SVG and PDF writers (from 6a), `krilla` if needed | 9 |

From the first plan, not needed: `egui_plot` and `krilla` for plots (6a wrote its own `plot` module with SVG, PDF and PNG output), `transform-gizmo-egui` (we drew the gizmo with egui ourselves, 5a), `egui_extras`, `memchr`, `fast-float2` (the parsers are our own), `zstd`/`xz2` (pure-Rust `ruzstd`/`lzma-rust2` were chosen), `serde` (only `serde_json`), `insta`.

Versions and license compatibility are checked in CI with `cargo-deny`. Only permissively licensed dependencies compatible with MIT/Apache-2.0 are used (the one exception is `libbz2-rs-sys`, see the Phase 1 notes).

---

## 4. Feature scope (v1.0 target)

### 4.1 Structure visualization
- Styles: ball and stick, space filling, stick, wireframe, polyhedral, thermal ellipsoids (ADP), partial occupancy (pie-slice spheres, as in VESTA)
- Unit cell, boundary by a fractional coordinate range, supercell display, lattice planes (hkl), views along [uvw] and along the (hkl) normal
- Bond search rules (element pairs, min/max length), hydrogen bonds, completing bonds and polyhedra at the boundary
- Magnetic moment and force vectors (arrows), labels, axis compass
- Several tabs, several phases in one scene
- Selection: click, box, lasso; by element, Wyckoff position and symmetry equivalents

### 4.2 Rendering and visual quality
- **Real time:** PBR materials, HDRI environment light, GTAO, soft shadows, outlines, depth of field, AgX tone mapping (Blender's default), TAA/SMAA, order-independent transparency (OIT) for transparent isosurfaces and polyhedra
- **Path tracer:** BVH (analytic spheres and cylinders + triangle meshes), progressive viewport preview, glass/metal/matte materials, a denoiser of our own (OIDN until 2026-12-12), tiled high-resolution rendering
- **Stylized:** toon/cel; pastel (9b); illustration (Goodsell style), line art and sketch on the optional list (2026-12-12)

### 4.3 Volumetric data
- GPU marching cubes: several levels, ± lobes, periodic tiling, coloring by another volume (e.g. ESP on a density surface)
- Slices: (hkl) or a free plane, perceptually uniform color maps (viridis and others), contours, line profiles
- Arithmetic: A − B − C, scaling, resampling, sphere and region integrals; spin densities (total and difference blocks)
- Direct volume rendering: ray marching + a transfer-function editor

### 4.4 Structure builder
- Transform gizmos (move and rotate, axis locks, snapping), undo/redo (200 steps and 1 GiB per tab)
- Add, delete and change atoms, periodic-table picker, vacancies, substitution (random or ordered doping)
- Cell operations: supercells and transformation matrices, primitive/conventional/Niggli, strain
- Slab builder ((hkl), layer count, vacuum, termination), heterostructures (ZSL lattice matching), adsorption sites (top/bridge/hollow) and placing molecules
- Molecule builder: fragment library, adding hydrogens, bond orders, quick geometry cleanup with UFF *(optional since 2026-12-09)*
- Selective dynamics / fixed-atom editor

### 4.5 Scientific analysis
- **Symmetry:** space-group detection (adjustable tolerance), standardization, Wyckoff positions, equivalent atoms
- **Diffraction:** powder XRD (form factors, Lorentz-polarization, multiplicity, pseudo-Voigt profile, thermal factor), neutrons, structure-factor table, importing and overlaying experimental patterns, kinematic SAED patterns
- **Morphology:** Wulff shapes from (hkl) + distance or surface energy, face families from the point group, face labels
- **Geometry and coordination:** distance, angle, dihedral, coordination number, BVS, polyhedral distortion indices, ECoN, partial RDF

### 4.6 Molecular chemistry
- Reading geometries, energies and frequencies from Gaussian and ORCA outputs (Phase 8); orbitals from Molden and .fchk *(optional)*
- Computing MOs and electron densities on a grid with GPU compute (HOMO/LUMO isosurfaces) *(optional since 2026-12-09)*
- Vibrational mode animation (Phase 7–8); IR/Raman spectrum plots when intensities are present *(optional)*

### 4.7 Animation
- Trajectories streamed from disk (gigabytes of data, no RAM limit), PBC unwrapping, trails
- Timeline, playback, interpolation between frames; NEB images
- Phonon and vibrational modes: amplitude and phase animation, displacement arrows
- Camera keyframes (a turning scene and so on)

### 4.8 File formats

| Format | Read | Write | Phase |
|---|:-:|:-:|:-:|
| CIF 1.1 / 2.0 | ✔ | ✔ | 1 |
| POSCAR / CONTCAR (VASP 4/5, selective dynamics) | ✔ | ✔ | 1 |
| XYZ / extXYZ | ✔ | ✔ | 1 |
| PDB | ✔ | ✔ | 1 |
| MOL / SDF | ✔ | ✔ | 1 |
| Compressed files (.gz .xz .bz2 .zst) | ✔ | ✔ | 1 |
| Magnetic CIF (.mcif, moments) | ✔ | — | 3 |
| Project file | ✔ | ✔ | 3 |
| CHGCAR / CHG / LOCPOT / ELFCAR / PARCHG / AECCAR | ✔ | ✔ | 4 |
| Gaussian cube | ✔ | ✔ | 4 |
| XSF (structure + 2D/3D grids) | ✔ | ✔ | 4 |
| XDATCAR | ✔ | ✔ | 7 |
| LAMMPS data / dump | ✔ | ✔ | 7 |
| phonopy (band.yaml, mesh.yaml, qpoints.yaml) | ✔ | — | 7 |
| ASE trajectory (.traj) | ✔ | ✔ | 7d |
| vasprun.xml, OUTCAR | ✔ | — | 8 |
| Quantum ESPRESSO (pw.x input/output) | ✔ | ✔ (input) | 8 |
| CASTEP (.cell / .castep) | ✔ | ✔ (.cell) | 8 |
| FHI-aims geometry.in / output | ✔ | ✔ (geometry.in) | 8 |
| Gaussian .log / .gjf (.fchk optional) | ✔ | ✔ (.gjf) | 8 |
| ORCA .out / .inp | ✔ | ✔ (.inp) | 8 |
| Molden | ✔ | — | optional |
| mmCIF | ✔ | ✔ | optional |
| SHELX .res / .ins | ✔ | ✔ | optional |
| VESTA .vesta | ✔ (import) | — | optional |

Output files written by programs (OUTCAR, .log, dump and so on) are only read; the structures in them are written to the equivalent input formats.

### 4.9 Export
- **Images:** PNG/TIFF (16-bit), EXR (HDR); up to 16K with tiled rendering; transparent background, DPI setting
- **Vector (SVG/PDF):** 2D plots (diffraction, RDF, Wulff shapes, slice contours, spectra) fully vector (done in 6a–6b). In the 3D scene, ball and stick, polyhedra and wireframe become vectors through the painter's algorithm; isosurfaces are embedded as raster (Phase 9).
- **Video:** PNG sequence, GIF, AV1 (MP4/WebM); H.264/H.265 when ffmpeg is on the system (Phase 7; built in 7b: PNG sequence, GIF, AV1 in MP4 and H.264 through ffmpeg)

---

## 5. Phases

Each phase ends with a demo, tests and a benchmark report. The next phase starts after your approval. The phase order can change as needed (it was rearranged on 2026-12-09, §0.3).

### Phase 0 — Skeleton and infrastructure
- Development environment ✔ set up (2026-12-05): Rust 1.100.1 (stable, MSVC target), Git 2.56.1, VS Build Tools 2022 17.14 + Windows SDK 10.0.26100. Build Tools 2022 was chosen over 2026 because it is better settled with `-sys` crates that use cmake/cc.
- **Prerequisite:** Smart App Control must be off on Windows. While it is on, it doesn't run unsigned programs built locally (the app itself, tests, `build.rs` scripts).
- `git init`, Cargo workspace, crate skeletons, rustfmt + clippy rules, CI (GitHub Actions: Windows + Linux; build, test, clippy, cargo-deny)
- winit + wgpu + egui integration; a VESTA-like layout with egui_dock (menu, toolbar, left tool strip, Style & Objects panel, 3D view, Output/Log panel, status bar), dark theme
- Camera: orbit, pan, zoom, orthographic and perspective, views along the a/b/c axes, smooth transitions
- Infrastructure: logging with `tracing`, error handling, a criterion benchmark skeleton, headless rendering tests without a window. CI machines have no GPU, so headless tests run on software drivers (Windows: WARP, Linux: lavapipe).
- **Done when:** the window opens and draws 1M test spheres as impostors, with FPS measured. The biggest technical risk is checked in the first week.

**Phase 0 results (2026-12-05, reference machine, Vulkan, a 1,026,895-atom SrTiO₃ 59×59×59 supercell):**

| Measurement | Result | Target |
|---|---|---|
| Offscreen 2560×1440 | 421 FPS (2.38 ms per frame) | ≥ 60 FPS |
| Offscreen 1920×1080 | 425 FPS | — |
| Window 1600×900 with the interface, vsync off | 498 FPS (p99 2.6 ms) | — |
| Window, vsync on | 144 FPS (the display refresh rate) | — |
| Generating 1M atoms and uploading them to the GPU | 20.5 MB, uploaded in 5 ms | — |

- 20 bytes per sphere; the vertex shader reads the data from a storage buffer (no instance buffer). The ray–sphere intersection is computed in a numerically stable way and the true depth is written (reversed-Z, Depth32Float).
- 31 tests pass: 26 unit tests and 5 GPU pixel tests (depth order, intersecting spheres, perspective and orthographic). The GPU tests pass both on the RTX 3050 and on the WARP software driver. The shader is also validated with naga without a GPU.
- Observations (input for Phase 2): FPS barely depends on the resolution, so the bottleneck is on the vertex side; GPU culling and LOD raise this ceiling. Moiré appears when atoms shrink to 1–2 pixels; MSAA/TAA will fix it.
- Two details specific to egui 0.38: fonts come with the `default_fonts` feature; egui expects native textures in gamma space (`Rgba8Unorm`), so the 3D view is shown through a second view of the same texture without sRGB decoding. Tool icons are drawn as vectors so they don't depend on an emoji font.
- **Approval (2026-12-05):** Phase 0 was approved. Feedback: the interface looks too much like VESTA. The layout stays, but the boxes, buttons and top tabs are redesigned with an original visual identity. This is done before Phase 1 (see §9 item 5).

### Phase 1 — Data model and core formats
- `core`: Lattice, Site (SoA), Structure (periodic or molecule), element database; command/undo infrastructure
- `symmetry`: space-group detection with moyo, expanding the asymmetric unit from CIF symmetry operations (symop/Hall), Wyckoff positions
- `io`: reading and writing CIF, POSCAR/CONTCAR, XYZ/extXYZ, PDB, MOL/SDF; format detection; compressed files
- Test corpus: hundreds of CIFs from COD (Crystallography Open Database, public domain); read→write→read tests; proptest
- **Done when:** the corpus is read and written without errors; symmetry results match the reference (spglib).
- **Decisions (2026-12-05):**
  - Files open in the app: File › Open (native file dialog, `rfd`) and drag and drop onto the window. Atoms are drawn by the existing sphere renderer; the Output panel and site table fill with real data. Bonds and the unit cell come in Phase 2.
  - Corpus: ~300 CIFs from COD (~10 MB) under `tests/corpus/cod/`, chosen to cover crystal systems, space groups, partial occupancy and disorder, and CIF dialects.
  - Symmetry reference: spglib, installed into Python with `pip`; a script writes spglib's result for each corpus file (space-group number, Wyckoff letters) to JSON, and the Rust tests compare moyo's result with it. The group declared in the CIF is kept as an extra check.
  - Project file extension: `.mergen` (the file itself in Phase 3).
  - *My decisions:* each row of a structure is one atom (element + occupancy); mixed sites are several rows at the same position (as in CIF). Positions are kept as `f64` Cartesian (Å); fractional coordinates are computed from the lattice. New crates: `mergen3d-io`, `mergen3d-symmetry`.

**Phase 1 results (2026-12-05):**

- **Formats:** CIF 1.1 (CIF 2.0 syntax included), POSCAR/CONTCAR, XYZ/extXYZ, PDB and MOL/SDF are read and written.
  - Files compressed with gzip, xz, bzip2 and zstd can be read and written.
  - The format is recognized from the file name first, from the contents when the name says nothing.
  - Writes are atomic: a temporary file is written first, then renamed. A write cut short doesn't damage the old file.
- **Corpus:** 300 CIFs from COD (3.7 MB).
  - Coverage: 71 different space groups, all seven crystal systems, 123 structures with partial occupancies; the largest has 2,700 atoms.
  - All are read without errors, written to each of the five formats and read back. POSCAR refuses to write partial occupancy; this is expected.
- **Comparison with spglib (spglib 2.8.0):**
  - Space-group numbers, symmetry orbits and site symmetries match in 300 of 300 structures.
  - Wyckoff letters are identical in 287 structures. In the other 13 the two programs put the origin in different places: spinel is 8a/16d/32e in one, 8b/16c/32e in the other. Both are correct descriptions of the same structure; the test accepts this consistent relabeling.
  - Agreement with the group declared in the files is 299/300. The exception is `9016568.cif` (ammonium chlorite, declared P4bm): the O and H atoms are missing from the file, and the remaining N and Cl really have P4mm symmetry. spglib finds P4mm too.
- **Property test (proptest):** 128 randomly generated crystals pass through each of the five formats.
- **Tests:** 127 tests pass in total (31 at the end of Phase 0). The tests were run on the GPU machine with `MERGEN3D_REQUIRE_GPU=1`. clippy (`-D warnings`), rustfmt and cargo-deny (licenses, bans, sources) are clean.
- **Read and write speed** (1,026,895 atoms):

  | Format | Size | Read |
  |---|---|---|
  | extXYZ | 55.5 MB | 182 ms |
  | POSCAR | 71.9 MB | 270 ms |
  | CIF (P1) | 59.6 MB | 1.33 s |

  - Writing extXYZ takes 283 ms.
  - Opening a 1M-atom XYZ in the app (reading, building the scene, uploading to the GPU) takes about 0.2 s; the target is under 2 s.
- **App:**
  - Opening files: File › Open (Ctrl+O), drag and drop onto the window, or a file name on the command line.
  - File › Save Structure As (Ctrl+Shift+S) chooses the format from the extension.
  - Reading and writing happen on a background thread; the interface doesn't freeze.
  - The Output panel and site table show real data: space group, Wyckoff position, site symmetry, lattice parameters, formula and Z.
  - Symmetry analysis is skipped above 20,000 atoms; this limit was set for large supercells.
  - The demo supercell can be built with a separate count per axis: the panel has a, b, c fields and an "a = b = c" link, and the command line takes `--supercell 2x4x3` (the user's request, 2026-12-05). Making supercells of opened files comes with the structure builder in Phase 5 (see §4.4).
- **Notes:**
  - COD's main server refused the connection. The corpus was downloaded from COD's official mirror at the University of Granada (`qiserver.ugr.es`); the data is the same (CC0). The download script tries the main server first.
  - bzip2 support comes from the pure-Rust `libbz2-rs-sys` crate.
    - This crate's license is the original bzip2 license: BSD-like, it only asks that the notice be kept.
    - An exception for this crate alone was added to `deny.toml`.
    - If wanted, `.bz2` support can be dropped and the exception removed.
  - cargo-deny's advisories check didn't run locally because git was not on PATH. CI only runs the license, ban and source checks anyway. (A separate `Advisories` workflow was added in the v0.2 hardening round.)
  - The project's own file format (`.mergen`) comes in Phase 3; File › Save Project stays disabled until then.
- **Approval (2026-12-05):** Phase 1 was approved. Request on the way: the demo supercell can be built with a separate count per axis (done, see App).

### Phase 2 — High-performance structure renderer
- Sphere and cylinder impostors, instancing, GPU-driven culling + indirect draw
- Bond search: cell list, periodic boundaries, element-pair rules, rayon
- Styles: ball and stick, space filling, stick, wireframe; unit cell; boundary range; bond completion
- Deferred pipeline: PBR, HDRI, GTAO, shadows, outlines, AgX, TAA/SMAA; toon and outline modes
- GPU picking (ID buffer), selection highlight, info on hover; labels with SDF text; axis compass
- **Done when:** 1M atoms + ~2M bonds at ≥ 60 FPS (on the reference hardware); visual quality approved through reference images.
- **Decisions (2026-12-05):**
  - Default color scheme: Jmol/CPK (the current table). Other schemes can be picked in Properties.
  - Look at start: **Realistic** (PBR, environment light, GTAO, soft shadows). Classic (plain Phong, no shadows) and Stylized (toon + outlines) are options.
  - Finding bonds: the element-pair table first (min/max lengths for common pairs); for pairs not in the table, covalent radii: a bond if the distance < r₁ + r₂ + 0.4 Å. Rules per pair can be edited in the interface.
  - The phase stays in one piece; it isn't split, with one demo and approval at the end.
  - *My decisions:*
    - The bond table is our own list with its sources named; VESTA's files are not copied.
    - Anti-aliasing with TAA: MSAA is expensive in a deferred pipeline.
    - The HDRI environment light is generated inside the program (a studio-like sky); no image is downloaded.
    - Partial occupancy is shown with pie-slice spheres, as in VESTA.

**Phase 2 results (2026-12-05):**

- **Done criterion met.** 1,026,895 atoms and 3,738,594 bonds (the target was ~2M bonds), RTX 3050, Vulkan, the camera turning every frame:

  | Mode | FPS | Frame time |
  |---|---|---|
  | Offscreen 2560×1440 | 71.2 | 14.0 ms (p99 19.7 ms) |
  | Offscreen 1920×1080 | 78.6 | 12.7 ms (p99 19.8 ms) |
  | Window 1600×900 with the interface, no vsync | 84.4 | 11.9 ms (p99 17.3 ms) |

  - Phase 0's 421 FPS were flat-shaded spheres only. The numbers now are those of the full pipeline: bonds, GTAO, shadows, TAA and AgX.
  - 75 FPS at 1080p with labels (up to 20,000) and a selection on.
  - A 135,000-atom cell drawn with a 2×2×2 boundary gives 1.1M spheres and 3.9M bonds: built in 189 ms, turning at 74 FPS.
  - The 1M-atom demo is built and uploaded to the GPU in 0.4 s (94.8 MB).
- **Renderer** (deferred):
  - Spheres and cylinders are ray-traced impostors. Data is pulled from storage buffers by vertex index.
  - G-buffer: albedo, normal + roughness, object ID, reversed-Z depth.
  - Two-pass GPU Hi-Z occlusion culling and indirect draws. The shadow map has its own culling pass.
  - Three lighting modes:
    - Realistic: PBR, a studio environment light generated in the program, GTAO, PCF soft shadows, AgX tone mapping.
    - Classic: Phong, no shadows.
    - Stylized: banded toon shading and outlines.
  - TAA works with Halton jitter. When the camera stops it accumulates up to 32 frames; a changed pixel restarts only itself (selection and hover marks don't make the rest of the image flicker).
  - With partial occupancy a site is drawn as a pie-slice sphere; the empty share is a light gray slice.
- **Selection and info:**
  - GPU picking reads the ID buffer: a 7×7 window around the cursor is read back without stalling the frame, and the nearest object within 3 pixels is taken.
  - Selection: click, adding with Shift/Ctrl, box selection with the Select tool, Ctrl+A, Esc, Ctrl+I.
  - Selected atoms get a tint and a highlight ring; the hovered object gets a fainter ring and an info card. The card has the fractional and Cartesian position, occupancy, Wyckoff position, site symmetry, atom number and image, or the bond length.
  - The Output panel lists the selection; with exactly two atoms selected it shows the distance between them.
  - Hiding and showing atoms with the Hide tool, Ctrl+H and Ctrl+Shift+H.
  - A double click makes the atom (or the middle of a bond) the rotation center; a double click on empty space fits the view.
  - Labels: SDF text (from the Hack font, with our own distance transform), OFF / SELECTED / ALL. Drawn after TAA, hidden behind atoms in front of them, light or dark depending on the background.
- **Bonds and boundary:**
  - Bond search with a cell list in O(N), across periodic boundaries, parallel with rayon.
  - Rules: the element-pair table (Allen 1987 bond lengths; for metal–oxygen, Brese & O'Keeffe 1991 bond-valence R₀ − 0.45 to R₀ + 0.85 Å), r₁ + r₂ + 0.4 Å for pairs not in the table. No metal–metal bonds when anions are present.
  - Bonds window: for every element pair in the structure, where its rule comes from (table, radii, edited, cations), min/max editing, on/off, and the count and length range of the bonds found. When the file has a bond list (MOL/SDF, PDB CONECT) it is used; the rules can be switched to.
  - Boundary window: fractional coordinate range (presets: 1×1×1, 2×2×2, 3×3×3, −1 → 2) and completion beyond the boundary (none, bonded neighbors, whole molecules). The number of atoms to draw is estimated first; more than 10 million is refused.
  - Rebuilding runs on a background thread; when only the boundary changed, bonds are not searched again.
- **Interface:**
  - A lighting picker in the Style panel; the BOUNDARY button and the Bonds row now work.
  - Properties window:
    - General: background color, lighting mode, ambient occlusion (strength and reach), shadows, outlines, exposure, line width, TAA.
    - Atoms: radius scale, color scheme (Jmol or RasMol CPK), color and radius per element.
    - Bonds: ball-and-stick bond radius.
  - Line width, selection ring and label size follow the display scale (DPI-aware).
  - Added to the command line: `--lighting`, `--style`, `--zoom`, `--background`, `--select`, `--labels`, `--boundary`, `--colors`, `--show` (open a window at start), `--window-shot` (an image of the whole window, panels included).
- **Reference images:** `docs/images/` (1280×800 renders and two full-window images):
  - SrTiO₃ in the three lighting modes
  - selection and labels
  - 1M atoms
  - a molecular crystal (COD 7229365, molecules completed outside the cell)
  - mixed Fe/Ni sites as pie spheres (pentlandite, COD 9000076), ball and stick and space filling
- **Tests:** 184 tests pass in total (127 at the end of Phase 1); 18 of them draw on a real GPU and check pixels: picking, selection rings, restarting a changed pixel, hiding labels. GPU tests share one device so they don't lock up the driver. clippy (`-D warnings`), rustfmt and cargo-deny are clean.
- **Notes:**
  - When the boundary or a bond rule changes, sphere numbers change, so the selection and hidden atoms reset.
  - The unit-cell frame draws only the 0–1 cell even when the boundary grows (like VESTA's default).
  - The RasMol scheme defines only 28 elements; the rest are deep pink, as in RasMol.
  - Mouse interaction (hover, click, windows) was tested with unit and GPU tests; a full-window image with a real cursor also showed the hover card. Trying it in real use is up to the user with the demo.
  - The selection counts spheres, not atoms. Atoms on the faces of the box are also drawn on the opposite face, so "select all" gives more than the atom count. The 59³ demo has 1,047,959 spheres for 1,026,895 atoms; the difference is 21,064 (corner Sr 60³ − 59³ = 10,621, face O 3 × 59² = 10,443). The user asked to keep this behavior (2026-12-05).
- **Approval (2026-12-05):** Phase 2 was approved.

### Phase 3 — Crystallographic display → **v0.1 (MVP)**
- Polyhedra (convex hull), thermal ellipsoids, ~~partial occupancy display~~ ✔ (done in Phase 2 with pie-slice spheres), vectors
- Lattice planes, [uvw]/(hkl) views, distance/angle/dihedral measurements
- Added from §4.1 (not assigned to a phase before): hydrogen bonds; lasso selection; selecting by element, Wyckoff position and symmetry equivalents
- Panels: atom table (virtual scrolling, 1M rows), symmetry information, structure summary; several tabs, phase overlay
- Saving and opening the project file; high-resolution image export
- **Done when:** v0.1 is a viewer equal to VESTA's structure-visualization features and much faster.
- **Decisions (2026-12-05):**
  - The phase goes in two parts, with a demo and an interim approval at the end of 3a.
    - **3a — Scene representations:** transparency, polyhedra, ellipsoids, vectors, lattice planes, [uvw]/(hkl) views, measurements, hydrogen bonds, new ways to select.
    - **3b — Panels and files:** atom table, symmetry and structure summary panels, several tabs, phase overlay, the `.mergen` project file, high-resolution image export.
  - Order-independent transparency (OIT) moved from Phase 4 to Phase 3. Polyhedra and lattice planes are drawn semi-transparent; Phase 4's isosurfaces use the same infrastructure.
  - Vectors come both from files and by hand: the extXYZ `forces` column and magnetic CIF (`.mcif`) moments are read automatically; vectors can also be given to sites by hand in a Vectors window.
  - Measurements persist in the scene: the line and value stay in the scene, are hidden and deleted from a list, and are saved in the project file.
  - *My decisions:*
    - Polyhedron centers: in the Polyhedral style, cations bonded to anions become centers automatically; ligands come from the bond rules and boundary completion. Centers can be switched on and off per element. Faces take the center atom's color; edges are drawn as lines.
    - Transparency technique: weighted blended OIT (McGuire & Bavoil 2013). Drawn in a separate pass after deferred lighting and composited before TAA, so the edges of transparent faces are smoothed too. Clicks find the atom behind transparent faces.
    - Ellipsoids are drawn from U_aniso; in every symmetry copy the tensor is rotated by its own operation (U′ = R U Rᵀ). The default probability is 50 % (ORTEP tradition), adjustable. Atoms with only U_iso are drawn as equivalent spheres. Ellipsoids are ray-traced impostors; principal-axis lines are optional.
    - Magnetic moments transform as axial vectors: m′ = det(R) · R m; when the operation has time reversal (1′), the sign flips too.
    - Hydrogen bonds: D–H···A, D and A ∈ {N, O, F}, H···A ≤ 2.5 Å and a D–H···A angle ≥ 120°. Drawn as a thin dashed line; off by default, switched on in the Bonds window.
    - Measurements are tied to the atom and its cell translation rather than the sphere number, so they don't vanish when the boundary changes. If one of the measured atoms is no longer drawn, the measurement is hidden.
    - Image export (3b): PNG (8/16-bit), TIFF (16-bit), EXR; up to 16K through tiled rendering; transparent background and DPI setting.
- **3b decisions (2026-12-05):**
  - *The user's decisions:*
    - `.mergen` is a single file with the structure embedded: settings, measurements and the camera as JSON, the structure itself in the file too; in Phase 4 volumetric data goes into the same container.
    - Phase overlay with alignment, as in VESTA: the second structure is added to the same scene and placed by a translation and an axis-mapping (rotation) matrix; each phase has its own visibility, style and boundary.
    - The atom table is read-only and synced with the selection: 1M rows with virtual scrolling, sorting, filters; selecting in the table selects in the scene, and atoms selected in the scene are highlighted in the table. Editing comes in Phase 5.
    - With several tabs only the active tab is on the GPU; the others stay on the CPU and are uploaded again on switching.
  - *My decisions:*
    - The project file is a standard ZIP (deflate): `project.json` and a structure per phase. The structure is embedded as the bytes of the file it was opened from, so the atom order stays the same on reopening and measurements, vectors and hidden atoms tied to atoms don't shift. The demo supercell is saved by its parameters. A native structure record for edited structures comes in Phase 5. ZIP reading and writing live in `io`, with no new dependency (flate2 + crc32fast).
    - A project is a tab (with all its phases). Save Project saves the active tab; opening a `.mergen` opens a new tab.
    - View settings (lighting, background, colors) belong to the tab and are saved in the project; a new tab inherits the active tab's settings.
    - The atom table, Symmetry and Summary are new dock tabs next to Output and Log.
    - Image export with the `png`, `tiff` and `exr` crates (all pure Rust); the `image` crate stays only for `--screenshot` and `--window-shot`. Tiles are drawn with a margin (so ambient occlusion isn't cut at tile edges); pixel-based sizes (line width, labels, outlines) are scaled to the output.

**Phase 3a results (2026-12-05):**
- **Speed holds.** 1,026,895 atoms and 3,738,594 bonds, RTX 3050, Vulkan, the camera turning every frame (with the transparency pass in the frame):

  | Mode | FPS | Frame time | Phase 2 |
  |---|---|---|---|
  | Offscreen 2560×1440 | 69.9 | 14.3 ms (p99 19.9 ms) | 71.2 |
  | Offscreen 1920×1080 | 77.6 | 12.9 ms (p99 19.1 ms) | 78.6 |

  The difference is 1–2 %, within the run-to-run spread.
- **Transparency:** weighted blended OIT (McGuire & Bavoil 2013). Drawn in a separate pass after deferred lighting, composited before TAA. Polyhedra and lattice planes use it; Phase 4's isosurfaces will too. Clicks find the atom behind a transparent face.
- **Polyhedra:**
  - The convex hull of the ligands bonded to the center. Only true face edges are drawn, even when a square face is two triangles.
  - Ligands come from periodic bonds, so polyhedra at the boundary are complete too.
  - Switched on with the Polyhedral style (`3`) or Objects › Polyhedra. Centers are chosen per element; by default, cations with 3–6 coordination bonded to anions. Opacity and edges can be adjusted.
  - Hover card: CN, shape name, volume, ⟨d⟩, distortion index (Baur 1974), ⟨λ⟩ (Robinson et al. 1971).
- **Thermal ellipsoids:**
  - The Cartesian U is computed from the CIF's U_aniso or B (Grosse-Kunstleve & Adams 2002). In every symmetry copy the tensor is rotated by the operation that made the copy (U′ = R U Rᵀ).
  - Probability from 1 to 99 % (default 50 %, scale 1.5382). Ellipsoids are drawn as ray-traced impostors.
  - Atoms with only U_iso get that U_iso's sphere. U's that are not positive definite are skipped and counted in a warning.
- **Vectors:**
  - Any three-component column can be a source: extXYZ `forces`, magnetic CIF moments or another column. Vectors can also be given to the selected atoms by hand (Cartesian or along a, b, c).
  - In magnetic CIFs the `_space_group_symop_magn_operation` and `_magn_centering` operations are read. Moments are given in axis unit vectors and distributed with m′ = θ · det(R) · R m (θ is time reversal). The magnetic group name (BNS/OG) is added to the summary.
  - The Vectors window picks the source, length (automatic or Å per unit), radius, color and tail or middle anchoring.
  - With the automatic scale the longest vector is 1.5 Å. Moments sit in the middle of the atom, so for them it is 3 Å; that way both tips stay outside the sphere.
  - Hovering an arrow shows its components, length and a, b, c components.
- **Lattice planes:** as many (hkl) as wanted in the Lattice Planes window. Each has its own spacing multiple, color and opacity; d is listed. Planes are clipped to the boundary box.
- **Orientation:** in the Orientation window, a view along the [u v w] direction or perpendicular to the (h k l) plane; the transition is animated.
- **Measurements:**
  - The Distance/Angle/Dihedral tools (`D`, `A`, `E`) collect atoms in order; the chosen ones are shown with rings.
  - The result stays in the scene as a dashed line and an orange value. Values are always drawn on top, and the atlas has signs such as ° and Å.
  - The Measurements window has the list, hide, delete, delete all and copy to the clipboard. The MEASURE readout shows the progress or the last value.
  - Measurements are tied to atoms and cell translations, so they don't vanish when the boundary changes. If one of their atoms is no longer drawn, the measurement is hidden and shows again when the atom comes back.
  - The same atom can't be chosen twice in one measurement. The dihedral value is written a little off the middle bond, so it doesn't cover the distance value of the same bond.
  - The dihedral sign follows the IUPAC rule.
- **Hydrogen bonds:** D–H···A (D, A ∈ {N, O, F}, H···A ≤ 2.5 Å, angle ≥ 120°), a thin dashed line. Switched on in the Bonds window; the criteria are adjustable.
- **Selection:**
  - In the Select tool, Alt + drag draws a lasso (spheres inside by the even–odd rule); Shift/Ctrl adds.
  - The Edit › Select menu selects by element, site, Wyckoff position or symmetry equivalents of the selected. Wyckoff letters and orbits come from the space-group analysis.
- **Added to the command line:** `--style poly`, `--plane H,K,L[:AT]`, `--hbonds`, `--ellipsoids PCT`, `--vectors COL[:S]` (`moments`, `forces`), `--measure I,J[,K[,L]]`, `--along U,V,W`, `--normal H,K,L`, `--show polyhedra|planes|vectors|measurements|orientation`.
- **Reference images** (`docs/images/`, 1280×800):
  - TiO₆ polyhedra
  - 50 % ellipsoids (COD 7229365)
  - the (1 1 1) and (1 -1 0) planes
  - distance, angle and dihedral in rutile
  - magnetic moments in a CsCl-type antiferromagnet (magnetic CIF)
- **Tests:** 228 tests pass in total (184 at the end of Phase 2). 24 of them draw on a real GPU and check pixels; the new ones test opaque and transparent meshes, ellipsoids, arrows and labels anchored to points. clippy and rustfmt are clean.
- **Notes:**
  - The lasso, the Select menus and the new hover cards were tested with unit tests, not by hand. Trying them in real use is up to the user with the demo.
  - Opening a new structure resets planes, hand-given vectors and measurements. Saving them in the project file comes in 3b (`.mergen`).
  - In ellipsoid mode, H atoms with only U_iso are drawn with their own U_iso spheres (like VESTA). In ORTEP, Mercury and Olex2 these are small fixed-radius spheres by default. This can be added as an option if wanted.
  - For magnetic moments, each atom's moment is computed from the first operation that takes the site to that atom. Whether the moment fits the site symmetry is not checked.
- **Approval (2026-12-05):** Phase 3a was approved; on to 3b.

**Phase 3b results (2026-12-06):**
- **Speed holds.** 1,026,895 atoms and 3,738,594 bonds, RTX 3050, Vulkan, window 1600×900 with the interface, vsync off, the camera turning every frame:

  | State | FPS | p99 |
  |---|---|---|
  | Atoms panel closed | 83.6 | 17.2 ms |
  | Atoms panel open, 1,026,895 rows | 84.2 | 17.1 ms |
  | Atoms panel open, filter `Ti z>0.5` (100,949 rows) | 83.8 | 17.4 ms |

  The same measurement was 84.4 FPS in Phase 2. The table draws only the visible rows; sorting and filtering run in parallel with rayon.
- **Atoms panel:**
  - Columns: index, site, element, fractional x y z, Cartesian X Y Z (Å), occupancy, Wyckoff letter and up to four of the file's per-atom columns (the length of three-component ones).
  - Clicking a header sorts by that column; a second click reverses the order.
  - Filter: names and row ranges widen the scope (`Ti O1`, `#1-100`), conditions narrow it (`z>0.5`, `Z<=3`, `occ<1`). Names not in the structure are shown with a warning.
  - Clicking a row selects the atom in the scene; Shift selects a range, Ctrl adds and removes, a double click makes the atom the rotation center. Atoms selected in the scene are marked in the table. "Selected only" filters to the selection, SELECT selects what is in the filter, COPY copies up to 200,000 rows as tab-separated text.
- **Summary panel:** title, file and format, formula and Z, space group and crystal system, cell parameters, volume and density, atom counts; COPY takes it as text.
- **Symmetry panel:** the short and full H-M symbols of the space group, the Hall symbol, crystal system, class, Bravais lattice; occupied Wyckoff positions and site symmetries; every operation with what it does in space (rotation axis, mirror, glide, screw, center).
- **Several tabs:**
  - Each opened file opens in a new tab next to the active one; each structure of a multi-block CIF (up to 16) becomes a tab of its own. Extra files on the command line open in tabs too.
  - View settings, camera, selection, hidden atoms, phases and project name belong to the tab. A new tab inherits the active tab's settings.
  - Only the active tab is on the GPU. The scene is uploaded again on switching: 1M atoms and 3.7M bonds (94.8 MB) take 26 ms.
  - Ctrl+Tab and Ctrl+Shift+Tab (or Ctrl+PageDown and Ctrl+PageUp) switch tabs, Ctrl+W closes one. Tabs don't switch while a background job runs.
- **Phase overlay:**
  - Added with ADD PHASE… in the Objects › Phases list or with `--phase FILE@X,Y,Z:STYLE`. The first phase is the document's structure; Bonds, Boundary and Symmetry are about it.
  - The Phase window sets visibility, style, placement and the boundary in the phase's own cell; removing the phase is there too.
  - Placement as in VESTA: one [uvw] direction of the phase is parallel to a direction of the first phase, a second direction points toward a second direction of the first phase; the origin is a fractional coordinate in the first phase's cell. The rotation is R = F_target · F_sourceᵀ, where F is the frame (â, b̂⊥, â×b̂⊥). Parallel or zero directions show an error message and the phase stays put.
  - Each phase is drawn in its own style. Bonds of ball-and-stick and stick phases are cylinders; bonds of wireframe phases are two-colored lines; polyhedral phases are drawn with their polyhedra. Displacement tensors rotate with the phase (U′ = R U Rᵀ).
  - The hover card shows which phase an atom comes from and its fractional coordinate in that phase's cell. Measurements can span phases.
- **Project file (`.mergen`):**
  - One ZIP: `project.json` and, under `structures/`, the files the phases came from, byte for byte and each file once. So the atom order stays the same on reopening; measurements, hand-given vectors and hidden atoms don't shift.
  - In `project.json`: each phase's source (file and CIF block, or the demo supercell), boundary, bond rules, visibility, style and placement; the view (camera, style, radius scale, colors and per-element color and radius, lighting, background, labels, polyhedra, planes, hydrogen bonds, ellipsoids, vectors, measurements, table filter).
  - ZIP reading and writing were written in `io` (flate2 + crc32fast, no new dependency). Python's `zipfile` reads our archives; archives written by other tools open too.
  - When a source file no longer exists at save time, the structure is written as CIF (with a cell) or XYZ and a note is left. On opening, missing or bad fields stay at their defaults and notes go to the Log.
  - File › Save Project (Ctrl+S), Save Project As…; opening a `.mergen` opens a new tab named after the project. `--save-project PATH` saves from the command line.
  - Tried end to end: a three-phase project was saved, the source files were deleted, the project was opened again. Phases, styles, camera, labels, lighting and measurement came back unchanged.
- **Image export** (File › Export Image… or the toolbar):
  - Sizes: 1, 2 or 4 times the view, 4K, 8K, 16K or by hand (at most 16,384 pixels per side). Formats: 8- and 16-bit PNG, 16-bit TIFF, OpenEXR (linear, half precision).
  - Tiles are 2048 pixels, drawn with a margin, so ambient occlusion and outlines are not cut at tile edges. Pixel-based sizes such as lines, rings, labels and outlines grow with the output.
  - A transparent background comes from drawing each tile on black and on white and computing alpha from the difference. DPI is written to the file (300 by default).
  - The interface doesn't freeze: tiles are drawn frame by frame, with progress in a window.
  - Times (8,640-atom demo, RTX 3050):

    | Size | Format | Time |
    |---|---|---|
    | 1920×1080 | 16-bit TIFF / EXR | 0.2 s |
    | 1920×1080, transparent | 8-bit PNG | 0.4 s |
    | 7680×4320 | 8-bit PNG | 5.3 s |
    | 16384×9216 | 8-bit PNG | 18.4 s |
    | 16384×9216 | EXR | 15.8 s |

    The 16K image shows no seams at tile joins.
- **Added to the command line:** several files (each in a tab), `--tab output|atoms|summary|symmetry|log`, `--filter QUERY`, `--phase FILE[@X,Y,Z][:STYLE]`, `--save-project PATH`, `--show phase|export`, `--image PATH`, `--image-size WxH`, `--image-format png8|png16|tiff16|exr`, `--transparent`, `--dpi N`.
- **Reference images** (`docs/images/`):
  - `phases.png`: a polyhedral rutile phase on rutile and a space-filling water molecule
  - `window-phases.png`: a reopened project, the Phase window and the Summary panel
  - `window-atoms.png`: the filtered Atoms table at 1M atoms
- **Tests:** 258 tests pass in total (228 at the end of 3a). The new ones include ZIP round trips and archives from other tools, saving and opening projects (also with the source file deleted), JSON round trips of view settings, phase placement and overlay, atom table filtering and sorting, the symmetry panel, tile splitting, transparency and reading back each format. clippy and rustfmt are clean.
- **Notes:**
  - The file's per-atom columns (forces, moments and the vectors drawn from them) come only from the first phase; these columns stay empty for the atoms of other phases.
  - No bonds are searched between phases; each phase is drawn with its own bonds only. Interface bonds, if needed, come with Phase 5's heterostructure builder.
  - Edits in the Phase window, ADD PHASE…, tab shortcuts and the Save Project dialogs were tested with unit tests, the command line and window images; not by hand with the mouse. Trying them in real use is up to the user with the demo.
  - The project file embeds opened files for now. A native structure record for structures edited in the interface comes in Phase 5, volumetric data in Phase 4 (the `version` field is there for this).
  - In the demo, the window was force-closed while a phase's boundary was being built at 6 million atoms; Windows recorded the window as "not responding". This was not counted as a bug. A memory limit for very large boundaries is to be handled with Phase 4's large volumes.
- **Approval (2026-12-06):** Phase 3b was approved; Phase 3 and v0.1 are done. On to Phase 4.

### Phase 4 — Volumetric data
- Readers and writers for the CHGCAR family (spin blocks included), cube, XSF; parallel memory-mapped parsing
- GPU marching cubes (several levels, ± lobes, periodic tiling, coloring by a volume), transparent isosurfaces (OIT comes in Phase 3)
- Slices, 2D maps, contours, line profiles; volume arithmetic and integrals
- Direct volume rendering + a transfer-function editor
- **Done when:** a 300³ CHGCAR opens in under 2 seconds and the isosurface slider runs without lag; outputs are compared with VESTA.
- **Decisions (2026-12-06):**
  - *The user's decisions:*
    - The phase goes in two parts, with a demo and an interim approval at the end of 4a.
      - **4a — Formats and isosurfaces:** reading and writing the CHGCAR family, cube and XSF; isosurfaces (± lobes, several levels, periodic tiling, coloring by another volume); embedding the volume in the project.
      - **4b — Slices, arithmetic and volume rendering:** slices, 2D maps, contours, profiles, volume arithmetic, integrals, direct volume rendering.
    - Slices are drawn in the 3D scene as a colored plane; the same slice opens with contours and line profiles in a new 2D Map tab in the bottom panel.
    - Grids that exceed GPU memory are reduced automatically. The data stays at full resolution on the CPU, so integrals and slices are fully accurate. If it doesn't fit on the GPU it drops to f16, then to 2× subsampling; the status bar says so.
  - *My decisions:*
    - The file is read at once and the numbers are parsed in parallel with rayon; no new crate is needed. If one becomes needed, it is asked about first.
    - CHGCAR values are kept as ρ·V_cell; like VESTA they are divided by V and shown in e/Å³. For ISPIN=2 the total and magnetization blocks, and also spin up and down ((total ± difference)/2), can be chosen. Noncollinear files have four blocks (total, m_x, m_y, m_z).
    - Isosurfaces are extracted with marching cubes in a GPU compute shader; periodic tiling follows the boundary box. Default colors: yellow positive lobe, cyan negative lobe; editable.
    - The volume is embedded in the project as the bytes of its source file (as with structures), compressed with deflate.
- **Decisions (2026-12-06, after the Phase 4a approval):**
  - *The user's decisions:*
    - The remaining work goes in two parts, with an interim approval: **4b** slices and the 2D map; **4c** volume arithmetic, integrals and direct volume rendering.
    - The slice plane is given by (hkl) and a distance, or through three selected atoms.
    - Volume arithmetic through a formula field: open volumes by the letters A, B, C…; the result is drawn as a new field and can be saved.
    - Integrals: spheres around an atom or a point. Bader analysis moved to Phase 6.
    - Releases are not made after every phase; only when the user asks.
- **Decisions (2026-12-06, after the Phase 4b approval):**
  - *The user's decisions:*
    - The result of the arithmetic becomes a new field of the open data in the same tab: picked in Isosurfaces, Slices and volume rendering, written to a file with Save Volumetric Data As.
    - The project keeps the formula and the source files (byte for byte); the result is computed again when the project opens.
    - Direct volume rendering with an unlit emission–absorption model; colors read as in the transfer function.
  - *My decisions:*
    - Formula language: letters A, B, C… (each a field of a file or of the open data), numbers, + − × ÷, ^, parentheses, abs, sqrt, exp, log, log10, min, max. The parser and evaluator are in `mergen3d-core`, no new crate; evaluation in chunks with rayon and in f64.
    - The result is on the open data's grid; different grids covering the same box are sampled onto it by trilinear interpolation, and a file with a different box gives an error.
    - Sphere integrals weight grid points by their volume share; cells cut by the sphere surface are subsampled 4×4×4. Atoms (selected, or all in the cell, with a radius per element) or a point in fractional coordinates; a separate column per field (spin data also gives the magnetic moment).
    - Volume rendering by ray marching on the GPU, from a separate 16-bit (filterable) 3D texture; it stops at opaque surfaces and writes into the same OIT accumulation as transparent surfaces. The transfer function has a color scale and draggable opacity points, with a value histogram behind them.
    - The perceptually uniform Viridis is added to the color scales (§4.3).

**Phase 4a results (2026-12-06):**
- **Measurements** (RTX 3050, i3-12100F, Vulkan; a synthetic SrTiO₃ charge density written with `cargo run --release -p mergen3d-io --example synthetic_chgcar -- N CHGCAR [--spin]`):

  | Job | Grid | Time |
  |---|---|---|
  | Reading a CHGCAR (491 MB) | 300³ | 0.40 s |
  | Reading a spin-polarized CHGCAR (611 MB) | 256³ × 2 | 0.47 s |
  | Opening a spin-polarized CHGCAR in the app (983 MB: reading, bonds, GPU upload) | 300³ × 2 | ≈ 1 s |
  | Recomputing the isosurface (555,000–865,000 triangles) | 256³ | 12.4 ms (median), at most 13.0 ms |
  | An isosurface filling 2×2×2 cells (7.6 million triangles) | 300³ | 135 ms |
  | A 40³ grid, one cell | 40³ | 1.5 ms |

  The targets were under 2 s for a 300³ CHGCAR and under 30 ms for a 256³ recompute. The measurements can be repeated with `--ignored` tests (`large_grids`, `headless`).
- **Formats:**
  - VASP: CHGCAR, CHG, PARCHG, AECCAR (densities; ρ·V is kept, divided by V and shown in e/Å³), LOCPOT (eV), ELFCAR. What a file holds is read from its name; a POSCAR with a grid whose name says nothing counts as a density and a note goes to the Log. For ISPIN=2, total and magnetization; for noncollinear, total, m_x, m_y, m_z. Augmentation lines are skipped. Written in Fortran layout (` -.12345678901E+01`).
  - Gaussian cube: Bohr or Å, molecule or crystal, each orbital of an orbital list a separate field. A single field when writing.
  - XSF: crystal and molecule, `BEGIN_BLOCK_DATAGRID_3D` blocks; writing includes the structure and all fields. Structures with partial occupancy are not written to XSF and POSCAR (error message).
  - The file is read at once and the numbers are parsed in parallel chunks with rayon; no new crate (`half` was already in the workspace).
- **Isosurfaces:**
  - Marching cubes in a GPU compute shader: one thread per cell, space reserved through an atomic counter; if the space runs out, the buffer grows and only the missing surfaces are computed again. Normals come from the field's gradient, so surfaces are smooth.
  - The case table is generated in code: on ambiguous faces the inner corners are kept apart, so neighboring cells agree and the surface is closed. A CPU version with the same table is the reference in tests: triangle counts match the GPU exactly, areas within 1e-4.
  - Levels: each with its own color, opacity, visibility; for signed data (orbitals, magnetization) two lobes in two colors at +level and −level. For densities the slider is logarithmic. The default level is chosen from the distribution of values (the top fifth for potentials).
  - When a periodic grid covers the unit cell, surfaces repeat across the boundary box and are cut at its faces; the inside of the cut surface is visible.
  - Coloring: by a field of the same file (magnetization on the total density) or by another file covering the same box (Other file…, e.g. LOCPOT on a CHGCAR); blue-white-red, spectrum, heat and gray scales. The range is found from the values at the grid points the surfaces cross (again with Fit); for values that change sign, blue-white-red is symmetric about zero. The second grid can have a different resolution; it is read on the GPU through trilinear interpolation.
  - Transparent surfaces mix with polyhedra and planes without ordering (OIT); opaque surfaces enter the G-buffer, ambient occlusion and shadows. Isosurfaces can't be selected; atoms behind transparent ones can be clicked.
  - Large grids: if a grid doesn't fit on the GPU within 1 GiB and the 3D texture limit, f16; if it still doesn't fit, every 2nd, 3rd… point (averaged with a tent filter). All values stay on the CPU. The GRID cell of the status bar and the window say how it is kept (`300×300×300 F32`, `F16 ÷2`).
- **Interface:** Objects › Isosurfaces… and the *Isosurfaces* box with the **Levels…** button in the Style panel; the window shows the data (quantity, grid, field choice, range, mean), levels, colors, options and the triangle count. File › Save Volumetric Data As: CHGCAR (all fields), cube (the field drawn, spin channels included), XSF.
- **Project:** the volume stays embedded with its source file (as with structures, deflate). `project.json` version 2: isosurface settings (by field name, levels, colors, scale, range) and the coloring file (under `volumes/`, byte for byte). If the source file is gone at save time, the volume is written again from the values read as CHGCAR/LOCPOT/ELFCAR (else XSF). Tried end to end: a project colored by a LOCPOT was saved, the LOCPOT was moved, the project was opened; coloring, scale and range came back.
- **Command line:** `--isosurface L[,L...]`, `--iso-field total|magnetization|up|down|NAME`, `--iso-opacity A`, `--no-isosurfaces`, `--color-by FIELD|FILE`, `--color-scale diverging|spectrum|heat|gray`, `--color-range LO:HI`. `--offscreen` and `--image` draw isosurfaces too; offscreen runs print the computation times.
- **Reference images** (`docs/images/`):
  - `isosurface-density.png`: bond charge in silicon, transparent, filling the boundary (synthetic 80³)
  - `isosurface-lobes.png`: the ± lobes of SrTiO₃ magnetization, cut at the boundary
  - `isosurface-colored.png`: a charge-density isosurface colored by magnetization
  - `window-isosurfaces.png`: a 300³ grid and the Isosurfaces window
- **Tests:** 285 tests pass in total (258 in v0.1); 3 tests for large-grid measurements run with `--ignored`. The new ones include writing and reading back each format (spin, augmentation lines, molecules), the case table and closedness, GPU–CPU isosurface comparison (f16 included), tiling and buffer growth, lighting, cutting, transparency and the color map, grid fitting rules, level ranges, the coloring range, the command line, view JSON and project round trips (also with files deleted). clippy and rustfmt are clean.
- **Notes:**
  - The demo and measurements used synthetic data; we have no real VASP output. The formats were written to the documented layouts of VASP and Gaussian and tested with round trips. Trying real files and a visual comparison with VESTA are for the demo and the end of 4b.
  - The Other file… and Save Volumetric Data As dialogs and the window's sliders were tested with unit tests, the command line and window images; not by hand with the mouse.
  - The f16 and subsampling path was tested in a GPU test and through the fitting rules. It was not tried in the app with a file of more than 268 million points; such a text file is over 5 GB.
  - The project ZIP doesn't use ZIP64; one embedded file can't exceed 4 GiB (about a 470³ spin-polarized CHGCAR). If it does, saving stops with an error message.
  - Rings showed on the surface in the first synthetic silicon data because the Gaussian contributions were cut at 3σ; the cause was the data generator, not the renderer. The generator was fixed.
- **Approval (2026-12-06):** Phase 4a was approved; on to Phase 4b. By the user's decision releases are not made after every phase: 4a was committed locally, with no push, tag or GitHub release.

**Phase 4b results (2026-12-06):**
- **Measurements** (RTX 3050, i3-12100F, Vulkan; synthetic data):

  | Job | Grid | Time |
  |---|---|---|
  | Sampling three slices, boundary of 2×2×2 cells (2,658,825 samples) | 300³ × 2 (spin) | 41.8 ms |
  | The (1 1 0) slice in silicon (152 × 108 = 16,416 samples) | 80³ | 0.4–0.7 ms |

  Changing color, range, contours or opacity doesn't resample; only one uniform on the GPU is written. The window stays at 144 FPS (the display refresh rate) in this scene.
- **Geometry** (`mergen3d-geometry::slice`):
  - The plane is kept in fractional coordinates as h·x = distance; for (hkl), h is an integer; for three atoms, h = (x₂−x₁)×(x₃−x₁), divided by its largest component. The Cartesian normal comes from the reciprocal lattice; the polygon is cut by the boundary box (`box_plane`, code shared with lattice planes). Collinear atoms are refused.
  - Slice frame: u in the plane and v = n × u; the smallest rectangle around the polygon. The u direction: c × n if l = 0 (c points up in the map; b for (100), [−1 1 0] for (110)), otherwise the shortest lattice vector in the plane (a for (001), [1 −1 0] for (111)); for three atoms, from the first to the second.
  - Contours with marching squares, rows in parallel with rayon; saddle cells are resolved by the cell average, cells outside the mask and non-finite cells are skipped.
- **Sampling** (`app::slices`): the spacing is 0.75 of the finest grid step; at most 2048 per side and 4 Mi samples in total (the spacing grows by 1.25 until it fits). All samples in parallel with rayon, by trilinear interpolation of the volume; samples outside the polygon are masked. Spin up and down are read from the total and magnetization with ±0.5 weights. For molecules the region is the grid's box.
- **Color scale:** linear or logarithmic; contours evenly spaced on the scale, ends excluded. Fit: for data that changes sign (the negative part at least 5 % of the peak), symmetric blue-white-red; for potentials, spectrum; for densities, a logarithmic heat scale if the smallest value is below 1 % of the largest (the low end at 1e-4 of the largest), else linear heat.
- **Drawing** (`render::slice`, `slice.wgsl`): values in an R32Float texture, read bilinearly by hand in the shader (without needing a filterable float texture). The polygon is a fan from the first corner; contours are measured in pixels with `fwidth` and keep the same width at every zoom. Slices are unlit (like lines in the G-buffer); opaque ones in the second geometry pass, transparent ones in the OIT pass (alpha = max(opacity, contour coverage)). Slices can't be selected; the atom behind a transparent slice can be clicked.
- **Interface:**
  - Objects › Slices… (and the *Slices* row in the Objects table): the list (visibility, name, field, remove; "(outside)" when the plane misses the boundary), *Add plane* with h k l, *Through 3 atoms* when three atoms are selected. For the selected slice: the plane (hkl and an *At* slider across the boundary, d and the distance from the origin), field, scale, range, Fit, Log, contour count and color, opacity, value range and sample count.
  - The 2D MAP tab: each sample is one texel of the texture; Å axes (`nice_step`), the polygon outline, contours, color bar (decade marks on a log scale, contour levels). The wheel zooms (0.5–200×), the right or middle button pans, a double click resets. At the cursor: u, v, the fractional coordinate and the value interpolated from the volume. A left drag draws a 400-point line profile with a plot below; a right click removes it; *Copy profile* copies it as text.
  - Export: PNG (longest side ≈ 1600 pixels, at most 8× magnification, transparent outside the polygon, contours blended once through a max-coverage buffer) and a text matrix (# header, NaN outside the polygon).
- **Project:** the view in `project.json` gained `slices` (plane hkl/distance or atoms with their labels, by field name, scale, range, log, contour count, color and opacity, opacity, visibility) and `map_slice`. Missing or bad fields keep their current value and a note goes to the Log.
- **Command line:** `--slice H,K,L[:DISTANCE]` (the middle of the boundary by default), `--slice-atoms I,J,K` (numbered from 1), `--slice-field`, `--slice-scale`, `--slice-range LO:HI`, `--slice-log`/`--slice-linear`, `--contours N` (≤ 64), `--slice-opacity`, `--map-image FILE`; `--tab map`, `--show slices`. `--offscreen` and `--image` draw slices and print the sampling time.
- **Reference images** (`docs/images/`):
  - `slices-3d.png`: (1 1 0) and (0 0 1) slices in silicon, logarithmic heat scale, under a transparent isosurface
  - `slice-map.png`: the 2D map of the (1 1 0) slice, eight contours (`--map-image`)
  - `window-slices.png`: the Slices window and the 2D MAP tab
- **Tests:** 300 tests pass in total (285 in 4a), 4 with `--ignored`. New: plane and frame geometry (hkl, three atoms, direction rules, outside the boundary), contour pieces (saddles, mask), sampling and mask, Fit rules, profile and text output, the PNG's transparent corners, axis step and color-bar marks, command line, project round trip, and in a GPU test unlit colors, contours, log scale, transparency and selecting the atom behind. clippy and rustfmt are clean.
- **Notes:**
  - The demo again used synthetic data; trying real VASP files and a visual comparison are for when files are found.
  - Profile dragging, zoom and pan on the map, the export dialogs, the *Through 3 atoms* button and saving and opening projects from the interface were tested with unit tests, the command line and window images; not by hand with the mouse.
  - Fixed during the demo: contours in the PNG looked dotted because pieces overlapped (switched to a max-coverage buffer); the (1 1 0) map was vertical (the direction rule for l = 0 became c × n); axis labels overlapped on the map (the step now follows the visible width).
- **Approval (2026-12-06):** Phase 4b was approved; on to Phase 4c. 4b was committed locally (`606dc5c`); no push, tag or release.

**Phase 4c results (2026-12-06):**
- **Measurements** (RTX 3050, i3-12100F, Vulkan; a synthetic spin-polarized SrTiO₃ charge density, 983 MB):

  | Job | Grid | Time |
  |---|---|---|
  | A field from a formula (`diff=A-B`), evaluation | 300³ × 2 | 28 ms (68 ms with adding the field) |
  | Sphere integrals around five atoms (total, magnetization, spin up and down) | 300³ × 2 | 60–75 ms |
  | Uploading the volume-rendering grid to the GPU (f16) | 300³ | 41 ms |
  | Volume rendering, boundary of 2×2×2 cells, offscreen 1600×900 | 300³ | 5.2 ms per frame (194 FPS) |
  | Volume rendering, silicon, offscreen 900×700 | 40³ | 2.1 ms per frame |

  Changing color, range, the opacity curve or density doesn't upload the grid again; only one uniform is written. The sphere integral took 1664 ms at 300³ in the first version; with row ranges and partial volume shares in cut cells it went down to 60 ms, with the same results within 1e-4.
- **Formula** (`mergen3d-core::formula`): letters (A–Z), numbers, `+ - * / ^` (also `−`, `×`, `÷`; `^` binds tightest and to the right), parentheses, abs, sqrt, exp, log, log10, min, max. It is compiled once into a small stack-machine program and runs over the grid in f64, in chunks of a few thousand points with rayon. Errors are reported with the character position.
- **Arithmetic** (`app::arithmetic`): each letter is a field of the open data or of another file; different grids in the same box are sampled onto the open data's grid by trilinear interpolation, a file with a different box is refused. The result is added to the open data as a new field and drawn; later formulas can use it. *Compute again* recomputes the field of the same name in place; *Edit* brings the formula back, *Remove* removes the field and the settings tied to it.
- **Sphere integrals** (`Volume::sphere_integrals`):
  - Each grid point carries a |V|/N share of the volume; on a non-periodic grid, points on the faces get trapezoid weights. On a periodic grid the sphere wraps around the cell edge.
  - In each (j, k) row, the i range that reaches the sphere is found from a quadratic equation (radius + half the cell diagonal); k slices run in parallel with rayon.
  - Points fully inside count in full. At points the surface cuts: if half the cell diagonal is larger than r/16 (a grid coarse for the sphere), 4×4×4 subsamples with trilinear interpolation; otherwise a linear partial-volume share clamp(0.5 + (r − d)/w, 0, 1), w = Σ|s_a·n| (unbiased).
  - Accuracy: the Sr sphere's volume at 300³ is 31.0601 Å³ (exact 31.0593); on a constant field, corner and center spheres within 2e-3; the share of a Gaussian within 2σ within 5e-3 at 48³ and 2e-3 at 100³; an eighth of a sphere at a non-periodic corner within 0.02.
  - Units: e for densities, μB for magnetization (and m_x, m_y, m_z), eV·Å³ for potentials, value·Å³ for the rest. Spin up and down are derived linearly as (T ± M)/2. Noise below 1e-9 of Σ|v| is zeroed in the sums.
- **Volume rendering** (`render::dvr`, `dvr.wgsl`):
  - The grid is in a separate R16Float 3D texture: ln(max(v, 1e-30)) on a log scale, v/max|v| on a linear one; the range is in a uniform. The sampler repeats on periodic grids and clamps to the edge otherwise; the hardware filters trilinearly.
  - A full-screen pass after transparent surfaces and before the OIT composite; it reads the depth texture so rays stop at opaque surfaces. The ray is cut by the region box in fractional coordinates (slab test); the region is the boundary box if the grid covers the cell, otherwise the grid's box.
  - The step is 1/1.5 of the finest grid spacing (diagonal/640 for very large regions), at most 640 steps per ray. The start is offset by per-pixel noise shifting by the golden ratio each frame; TAA wipes out the bands. Each step has α = 1 − exp(−opacity × extinction × step); the ray stops when the total opacity passes 0.995.
  - Extinction = density² × 16 / the box's mean edge (Å⁻¹). The result goes into the OIT accumulation with a weight from the light's mean depth.
- **Transfer function** (`app::volume_render`): 256 RGBA8 entries in a uniform; color from the scale, opacity linear between sorted points (the ends at 0 and 1). Shapes Ramp, Valley, Band, Flat. Fit: for data that changes sign (if not a potential), a blue-white-red Valley with the range at the 0.999 percentile of ±|v|; for potentials a linear spectrum; for densities spread over decades (if not ELF) a logarithmic Viridis with the top at the 0.9995 percentile and the bottom at 1e-4 of it; otherwise linear Viridis. The histogram has 128 bins from at most 1M samples, square-root scaled.
- **Interface:**
  - Utilities › Volume Arithmetic…: operand rows (letter, source, field, grid size), *Add operand*, *Open file…*, formula and name, an error or missing-letter warning, *Compute* / *Compute again*, the list of fields made.
  - Utilities › Sphere Integrals…: atoms in the cell / selected atoms / a point; radii per element (back with *Covalent radii*), *Integrate*; a table (position, radius, each column with its unit, volume), sphere and cell totals, the spheres' share of the cell volume, *Copy* (tab-separated text).
  - Objects › Volume Rendering… (and the *Volume* checkbox with *Look…* in the Style panel, the *Volume rendering* row in the Objects table): field, opacity curve over the histogram (click to add, drag, right click or double click to delete; value and opacity at the cursor), color bar, Low/High, Linear/Logarithmic, color scale, shape buttons, *Fit range* / *Fit all*, density, a note on the grid on the GPU.
  - Viridis was added to the color scales; it can be chosen for isosurface coloring, slices and volume rendering.
- **Project:** `project.json` version 3. The formulas' source files are under `volumes/operands/` byte for byte; `derived` holds each field's name, formula and operands and is recomputed in order on opening (fields whose source file can't be read at save time are left with a note in the Log). The view gained `integrals` (spheres, point, radii) and `volume_render` (visibility, field, scale, log, range, opacity points, density).
- **Command line:** `--formula NAME=EXPRESSION` (repeatable), `--operand L=FILE[:FIELD]` (`.` for the open data), `--integrate cell|X,Y,Z[:R]` (prints the table with `--offscreen`), `--radii EL=R,…`, `--volume`, `--volume-field`, `--volume-range LO:HI`, `--volume-log`/`--volume-linear`, `--volume-colors`, `--volume-opacity ramp|valley|band|flat`, `--volume-density`; `--show arithmetic|integrals|volume`. `--offscreen` and `--image` draw volume rendering and print the upload time.
- **Reference images** (`docs/images/`):
  - `volume-rendering.png`: a 300³ charge density, 2×2×2 cells, logarithmic Viridis, wire frame
  - `volume-silicon.png`: volume rendering in silicon, rays stop at the atoms
  - `window-volume.png`, `window-integrals.png`, `window-arithmetic.png`: three windows on 300³ data
- **Tests:** 318 tests pass in total (300 in 4b), 4 with `--ignored`. New: formula precedence, functions, letters, chunks on a large grid and error messages; file and field differences, interpolation on a different grid, rebuilding fields in order; sphere volume and charge (constant field, Gaussian, non-periodic corner, box integral); charge and moment around atoms; Fit rules and the transfer function; volume-rendering parameters; in a GPU test opaque and thin volumes, zero opacity, a ray stopping at an atom and log-scale colors; command line and project round trip. clippy and rustfmt are clean.
- **Notes:**
  - The demo again used synthetic data; trying real VASP files (e.g. an A − B − C charge difference, atom charges close to Bader) is for when files are found.
  - Adding, dragging and deleting points with the mouse in the transfer-function editor was tested with window images and unit tests; not by hand.
  - Bader analysis is in Phase 6.
- **Approval (2026-12-06):** Phase 4c was approved; Phase 4 is done. 4c was committed locally; no push, tag or release (v0.2.0 to be released when the user asks).

### Phase 5 — Structure builder
- The features of §4.4: gizmos, atom operations, cell operations, slabs/heterostructures/adsorption, selective dynamics. The molecule builder and UFF moved to Phase 7 (optional since 2026-12-09).
- **Done when:** a realistic workflow can be done in the interface from start to end (e.g. a TiO₂(110) slab → molecule adsorption → fix the bottom layers → POSCAR).
- **Decisions (2026-12-06, after the Phase 4c approval):**
  - *The user's decisions:*
    - The phase goes in three parts with interim approvals: **5a** editing foundations; **5b** cell operations and doping; **5c** surfaces (slabs, heterostructures, adsorption).
    - The molecule builder (fragment library, adding hydrogens, bond orders, UFF) was deferred to Phase 7 (optional since 2026-12-09). In 5c adsorbates come from a small ready list and from open files.
    - In a crystal with symmetry, a *Keep symmetry* switch, on by default: edits are made on the site in the asymmetric unit, and equivalent atoms change together (a site leaving a special position multiplies). With the switch off, the structure goes down to P1 and each atom is edited on its own.
    - Interaction: an on-screen gizmo (axis arrows, rotation rings) and Blender shortcuts: G to move, R to rotate, X/Y/Z (or a/b/c) axis locks, typing a number for an exact value, snapping with Ctrl; a numeric input panel next to it.
    - A separate edit mode, entered with Tab or EDIT DATA. In the mode the gizmo shows, edit shortcuts work and the left tool strip turns into editing tools; outside the mode the structure doesn't change and the existing shortcuts stay the same.
  - *My decisions (5a):*
    - Every change goes through the core's `Edit` + `History` (prepared in Phase 1); undo/redo per tab, 200 steps; Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y; the Edit menu says e.g. "Undo Move 3 atoms". Only structure changes are undone, not view settings.
    - When a site changes while symmetry is kept, that site's orbit is expanded again (the same path as opening a CIF); the selection stays on the atoms of the edited sites. Going down to P1 makes each atom its own site, keeps the labels and sets the symmetry to `P 1`; this can be undone too.
    - The gizmo is drawn with egui over the 3D view (constant size on screen, always in front); axes are Cartesian, lattice (a, b, c) or view. With Ctrl the step is 0.1 Å or 5°; 1/24 of a fraction on a lattice axis. While dragging only positions are written to the GPU; bonds and polyhedra are rebuilt on release.
    - Shortcuts in the mode: G, R, X or Delete (delete), Shift+A (add from the periodic table), Shift+D (duplicate), Esc or right click to cancel, Enter to confirm. Adding puts the atom bonded to the selected atom at a bond length, or at the cursor on the screen plane through the selection's centroid; also numerically by fractional or Cartesian coordinates.
    - Structure Data window (Edit › Edit Data…): cell parameters (keeping fractional or Cartesian positions), space group (number or symbol; expanded again when changed), a site table (label, element, x, y, z, occupancy, Uiso) edited cell by cell, adding and deleting rows. It won't look like VESTA's window; it uses the Instrument look.
    - File › New: a molecule or a crystal (a, b, c, α, β, γ and space group), an empty structure in a new tab.
    - Selective dynamics: fixing x/y/z for the selected atoms; fixed atoms are marked in 3D and get a column in the Atoms table; written to POSCAR (the column has been read and written since Phase 1).
    - Project: an edited phase is embedded as a lossless native record. *(Changed in practice: the record is JSON throughout; numbers read back bit for bit through serde_json's `float_roundtrip` feature and are compressed with deflate inside the ZIP. Binary arrays were not needed; see the Phase 5a results.)* Unedited phases keep their source files as before. History is not written to the project.
    - In a tab with volumetric data, editing atoms doesn't affect the grid; if the cell changes, the grid moves with the cell in fractional terms and a note goes to the Log.
    - Target: 60 FPS while dragging 1,000 atoms in a 1M-atom scene; the rebuild on release under 0.3 s at 1M atoms.
- **Phase 5a results (2026-12-07):**
  - **Core** (`mergen3d-core`):
    - `edit`: `History` with a length (200) and memory (1 GiB) limit; the edits `ReplaceContents` (cell, sites, atoms, bonds, symmetry, columns together), `SetPositions`, `SetSpecies`, `SetColumn`, `SetLattice`, `TranslateAtoms`, `SetTitle`. Each keeps what it overwrote; undo is bit for bit the same.
    - `build`: the editor's operations: `move_atoms`/`place_atoms`, `add_atoms`, `delete_atoms`, `set_element`, `set_fixed`, `set_lattice`, `set_space_group`, `reduce_to_p1`, and for the site table `set_site`, `append_site`, `remove_site`, `set_atom`. While symmetry is kept, a site changes and its orbit is expanded again the way a CIF is opened (copies within 0.1 Å merge); a site leaving a special position multiplies. New labels come from `next_label` (O3, O4…).
    - `display`: the rebuild got faster: bonds already sorted are not copied; boundary images, the neighbor table and molecule components (union–find, now merging by size) side by side; neighbor completion without a HashSet and in parallel; sorting is skipped when the inner spheres are already sorted. During scene building, pair statistics and polyhedron ligands run side by side with the display model (`rayon::join`).
  - **Symmetry:** `tables::declared_symmetry` gives the space group with its operations from a number (standard setting) or an H-M symbol (`P21/c`, `Fd-3m:1`, `Pnma`); `hm_name` writes the setting (`:1`, `:2`, `:H`, `:R`).
  - **App:**
    - Edit mode (`ui::edit`): the left strip has Select, Move, Turn, Add; the gizmo is drawn with egui (axes x y z or a b c); the G/R modes have axis locks, typed values, Ctrl snapping, Enter or click to confirm, Esc or right click to cancel. Panel: Keep symmetry, axis set, and the Move, Turn, Add and Fix rows. A periodic table for Add and for changing elements.
    - Preview: up to 5,000 atoms the scene is rebuilt at every step (bonds and equivalent atoms follow too); in larger structures only the selected spheres slide on the GPU and the scene is built on release.
    - `app::editing`: every operation goes `perform_edit` → `History` → `show_edited`; the selection, hidden atoms and measurements stay when atom numbers are kept. In a tab with volumetric data, if the grid covers the cell, it stretches with the new cell and a note goes to the Log.
    - Structure Data (`ui::data`): cell (keeping fractional or Cartesian positions), space group (number or symbol, a warning for a cell that doesn't fit the crystal system), *Reduce to P1*, the site or atom table row by row (+ Add, Apply, Cancel, Delete); numbers can be written with commas and as fractions (`1/3`). New Structure: a crystal (cell, space group) or a molecule, in a new tab, in edit mode.
    - Selective dynamics: a `selective_dynamics` column (whether x, y, z are free); x/y/z buttons in the panel (`x~` when mixed), All, Free; squares and axis letters in the warning color in 3D (at most 5,000 markers); a *Fixed* column in the Atoms table (`x · z`).
    - Native record (`app::record`): `mergen3d-structure` v1 JSON: title, cell vectors, pbc, sites (U_aniso included), atoms, bonds, symmetry operations, columns, extra info; validated on reading.
    - Project version 4: the phase of an edited or new structure has `"edited": "structures/k/structure.json"` and, when needed, `"grid"` (the grid's box); a structure without a source file is kept by the record alone (`Built`). Old projects still open.
  - **Command line:** `--edit`, `--move`, `--turn`, `--element`, `--delete`, `--add`, `--fix`, `--cell`, `--space-group`, `--no-symmetry`, `--new crystal|molecule`, `--save-structure`; `--show data|new`. Example: `--new crystal --cell 5.64,5.64,5.64,90,90,90 --space-group Fm-3m --add Na@0,0,0 --add Cl@0.5,0.5,0.5` → Fm-3m, 8 atoms, 2 sites in the CIF.
  - **Measurements** (reference machine, 1,026,895 atoms, 205,379 Sr atoms moved by 0.1 Å):

    | Step | Before | After |
    |---|---|---|
    | Bond search | 120 ms | 120 ms |
    | Display model + statistics + ligands | 280 ms | 110 ms (side by side) |
    | GPU upload | 65 ms | 63 ms |
    | Total (`show_edited`) | 500 ms | 330 ms |

    By hand in the interface: while dragging 1,000 atoms (`#1-1000` → SELECT in the Atoms table) with the gizmo, frames take 6.5–7.3 ms (≈140 FPS; target 60 FPS ✔); 310 ms on release.
    The rebuild target was 0.3 s; it stayed at 0.31–0.33 s. Most of the rest is the bond search; the next step would be refreshing bonds locally around the edited atoms (in 5b or Phase 10).
  - **Tests:** 354 tests pass in total (318 in Phase 4), 4 with `--ignored`. New: undoing edits bit for bit and the memory limit; moving with symmetry kept, leaving a special position, adding, deleting, changing elements, going down to P1; changing the cell and the space group, site rows (adding to an empty crystal included); descriptions and the column of fixing; space-group symbols; record round trips and refusing broken records; carrying edited and new structures in the project; number parsing and the crystal-system check in Structure Data; the order of spheres in the display model; the command line. clippy and rustfmt are clean.
  - **Tried by hand (2026-12-07):** on 3×3×3 SrTiO₃ and rutile from scratch: gizmo arrows and rings, G Z 1.5 Enter, R and canceling with a right click, Ctrl+Z/Ctrl+Y, editing rows in Structure Data (a `1/24` fraction) and adding a site (Tab between fields), New Structure (P42/mnm → Ti 2a, O 4f, 6 atoms), Fix z markers, deleting a site with X, changing an element with E (O1 → F1), the Add tool; dragging and rebuilding at 1M atoms. Found and fixed:
    - The gizmo got lost among bonds of the same color in a dense scene: a dark edge was added under its lines.
    - The Add tool computed the direction from drawn bonds only; at an atom on a cell corner the new atom landed on the image of a neighbor across the boundary (0.38 Å). Now all of the atom's bonds (with their images) are counted; for an atom surrounded on all sides the direction is up on the screen.
    - The info card, Output, Atoms table and Structure Data showed `-0.00000`: values that round to zero are written without a sign.
  - **Known limits:**
    - While dragging, an atom crossing the cell boundary shows (in the rebuilt preview) with its image on the other face; the gizmo stays where it is dragged.
    - In large structures only spheres slide while dragging, so bonds of the selected atoms are drawn stretched; fixed on release.
    - When a supercell is edited, symmetry is found for the whole cell; the site column of the Objects table writes the atom count with the Wyckoff letter (`27a`) — the same when a supercell file is opened (since Phase 3). *(Fixed in 5b.)*
    - Cell parameters are not forced to the crystal system, only warned about.
    - Going down to P1 keeps the labels; sites with anisotropic U are split into `label_k` per copy.
    - Changing an element freely (not P1, a structure without a site list) drops U_iso.
    - Assigning a space group to a large P1 structure is O(n²) (while orbits are merged).
    - In large structures fixed-atom markers don't follow the atoms while dragging; they come into place on release.
    - While a text field has focus, Tab moves the focus in egui and doesn't toggle edit mode.
- **Approval (2026-12-07):** Phase 5a was approved. It was committed locally and pushed to GitHub with the 4a–4c commits (CI moved to `actions/checkout` v5, CI green); no tag or release (v0.2.0 to be released when the user asks).
- **Phase 5b decisions (2026-12-07, after the 5a approval):**
  - *The user's decisions:*
    - Interface: one window, *Edit › Transform…*, three tabs: **Cell**, **Strain**, **Doping**; in the Instrument look. Every operation can be undone; edit mode is not needed.
    - Symmetry: supercells, transformation matrices and Niggli give P1; site labels stay as atom groups (Ti1 → 8 atoms). Standardizing (conventional or primitive cell) assigns the space group moyo found, with its sites.
    - Doping and vacancies: **random** (seeded; the same seed gives the same result) and **farthest spreading** (dopants as far from each other as possible by periodic distance; farthest-point). Partial occupancy and counting distinct configurations are not in 5b.
    - Strain: a percentage per axis and, if wanted, the full tensor (Voigt, 6 components); atoms keep their fractional coordinates; one structure is made (no series).
  - *My decisions (5b):*
    - **Cell tab:**
      - Supercell: a, b, c counts and an "a = b = c" link (as in the demo panel).
      - Transformation matrix P: rows give the new a′, b′, c′ in terms of the old a, b, c (pymatgen/ASE order; rows labeled a′ = …), fractions can be typed (`1/2`); also a fractional origin shift. det P ≤ 0 is refused. The new cell's atoms are collected from translated copies of the old atoms; copies within 0.01 Å merge. With a fractional P, if the structure lacks those translations, the atom count doesn't match the expected one and a warning is shown.
      - Reduce: **Niggli** (moyo's public `Lattice::niggli_reduce`; no new crate), **Primitive** and **Conventional** (moyo's standard cells, with the tolerance of the symmetry search).
      - Preview: the new cell as a dashed box in 3D; the new cell parameters and atom count in the window. *Apply* applies it.
    - **Strain tab:** in the per-axis mode the lengths a, b, c change by their own percentages (angles stay); in the tensor mode the cell vectors are multiplied by (I + ε) with the Cartesian ε (εxx εyy εzz εyz εxz εxy, tensor components; shear γ/2). The volume change is shown.
    - **Doping tab:**
      - Target: the selected atoms; without a selection, an element or a site (dropdown).
      - Amount: a count or a percentage (the rounded count is shown).
      - Operation: change to another element (periodic table) or a vacancy (delete).
      - Method: *Random* (seed field, new-seed button) or *Spread* (the first atom from the seed, the next ones with the largest periodic distance to those chosen; ties go to the smaller number).
      - Preview: the atoms that will change are selected in the scene; *Apply* applies it. A structure with symmetry goes down to P1 first; the changed atoms become a site group with a new label (Nb1).
      - Random numbers from a short SplitMix64 in the core (no new crate); the same structure and seed pick the same atoms on every machine.
    - The result is in the same tab and can be undone (`ReplaceContents`); a *New tab* option in the window opens the result in a new tab.
    - When atom numbers change (supercell, transformation, vacancy), the selection, hidden atoms and measurements are cleared; substitution keeps the numbers.
    - In a tab with volumetric data, strain takes the grid along with the cell (as in 5a); with supercells, transformations and reductions the grid stays in its old box and a note goes to the Log.
    - The `27a` in the Objects table is fixed: Wyckoff multiplicity relative to the standard cell (1a), the atom count in a separate column.
    - Command line: `--supercell` also applies to an opened file (without a file, the demo as before); `--transform 1,-1,0/1,1,0/0,0,1` and `--origin x,y,z`; `--reduce niggli|primitive|conventional`; `--strain 1,1,-0.5` (percent, a b c) and `--strain-tensor xx,yy,zz,yz,xz,xy`; `--substitute Ti:Nb:10%`, `--vacancy O:2`, `--spread`, `--seed N`; `--show transform`.
    - Target: making a 1M-atom supercell (SrTiO₃ 59³) in under 0.3 s (display excluded); *Spread* picks 1,000 dopants among 1M candidates in under 1 s.
- **Phase 5b results (2026-12-07):**
  - **Core** (`mergen3d-core`):
    - `cell` (new): `CellChange` (a row-order matrix + fractional origin; `supercell`, `integral`, `determinant`, `lattice`, `expected_atoms`), `changed` and `change_cell`. The new cell's atoms are collected from the translations in the corner box; with a fractional matrix, copies of the same species within 0.01 Å merge through a periodic hash grid; if the atom count doesn't match n·|det| it is refused (`BuildError::Mismatch`). The limit is 10 million atoms (`MAX_ATOMS`). Strain: `strained_axes`, `strained_tensor`, `strain`; the space group stays if all operations preserve the metric (WᵀGW = G), otherwise P1.
    - `doping` (new): `SplitMix64`, `choose` (Random: a partial Fisher–Yates; Spread: farthest point with a cell grid, updating at each step only the cells within reach of the last chosen; ties go to the smaller number), `substitute`, `vacancies`, `sort_by_element`. Changed atoms become a new site group through `next_label`.
    - `build`: the core of `set_space_group` was split out as `with_space_group` (for standard cells); `BuildError` gained `Singular`, `TooMany`, `Mismatch`, `NoCandidates`.
  - **Symmetry** (`mergen3d-symmetry`):
    - `standard` (new): `niggli_change` (moyo `Lattice::niggli_reduce`, P = Tᵀ) and `standardized` (moyo's `std_cell` / `prim_std_cell`; analyzed again and given its sites through `with_space_group`; no H-M symbol is written for the primitive cell of a centered group).
    - `Analysis::cells_per_standard` and `multiplicity`: the Wyckoff multiplicity is the orbit size ÷ the number of standard cells in the cell.
    - `translations` (new, for a slowness found when trying by hand): in a supercell moyo matches every candidate translation against all atoms and stores the permutations, a cost of the atom count squared (6,144 atoms 0.48 s, 18,432 atoms 4.6 s). Now, in cells of more than 64 positions, pure translations are found first: a candidate is checked only if it isn't already in the group generated by those found (in mixed order, with early exit), the group grows by closure, and the primitive basis comes out of an integer Hermite normal form (mod n); moyo gets the primitive cell, and the operations (skipping those that aren't integral in the input cell, as moyo does), orbits, Wyckoff letters and site symmetries are carried back. Both paths give identical results in tests. The tolerance is half of moyo's: any translation taken here is one moyo would take too.
    - A nearly-repeating cell (a supercell with a few defects) holds moyo for seconds (one vacancy in 6,144 atoms: 2.9 s). moyo's number of matches is estimated (atoms of the rarest species × the atoms expected before the first failed match); above 10⁶ (≈0.4 s) the search is skipped (`SymmetryError::TooSlow`), as the Symmetry panel and the Log say.
  - **App:**
    - `ui::transform` (new): Cell (Supercell / Matrix / Reduce), Strain (axes or tensor) and Doping tabs; a summary (parameters, volume, atom count; warnings for det ≤ 0, exceeding the limit and fractional matrices); a dashed box with rings in 3D and a′ b′ c′ labels; the dopant element from the periodic table (`TableFor::Dope`).
    - `app::transform` (new): `change_cell`, `reduce_cell`, `strain_cell`, `preview_doping`, `apply_doping` (applies the previewed selection as it is), `sort_atoms`; the result goes to the history or to a new tab named "title — description".
    - The `27a` in the Objects table is fixed: 2a and 4f in a rutile supercell, the atom count in a separate column. Grid rule: if atoms kept their fractional coordinates (strain), the grid moves with the cell; with supercells and new bases it stays in its box, with a note in the Log.
  - **Command line:** `--supercell` edits an open file or a new structure; `--transform`, `--origin`, `--reduce niggli|primitive|conventional`, `--strain`, `--strain-tensor`, `--substitute FROM:TO:N|N%` (FROM an element, a site or `selection`), `--vacancy FROM:N`, `--spread`, `--seed`, `--sort-atoms`; `--show transform`. Example: NaCl → `--reduce primitive --supercell 2x2x2 --substitute Na:K:25% --spread --vacancy Cl:1 --sort-atoms` → POSCAR `Na Cl K / 6 7 2`.
  - **Measurements** (reference machine):

    | Job | Atoms | Time |
    |---|---|---|
    | Making the 59³ SrTiO₃ supercell (core) | 1,026,895 | 35 ms (target 0.3 s ✔); display in the interface 0.43 s |
    | 1,000 dopants among 1M candidates, Spread | 1,000,000 | 223 ms (target 1 s ✔; the first version without a grid took 2.37 s) |
    | 1,000 Nb among 205,379 Ti in the interface, Spread | 205,379 | ≈110 ms |
    | Symmetry of a 32×32×3 rutile supercell | 18,432 | 10 ms (4.6 s before) |
    | Showing the same supercell after an edit | 18,432 | 222 ms |
    | One vacancy in 6,144 atoms: symmetry | 6,143 | "not searched" in 1.5 ms (2.9 s before) |
    | Showing 18,432 atoms with one vacancy | 18,431 | 22 ms |

  - **Tests:** 381 tests pass in total (354 in 5a), 7 with `--ignored` (timings). New: supercell copies and labels, undo being bit for bit the same, fractional F→P, refusing incompatible, singular and too-large matrices, a skewed matrix + origin, the orthohexagonal cell, symmetry under strain; SplitMix64 reference values, repeating with a seed, Spread with the grid equal to brute force (skewed cell, slab, molecule), substitution, vacancies, sorting; Niggli, standard cells and back, `cells_per_standard`; analysis directly and through the primitive cell giving the same result (rutile, NaCl, a skewed cell, a 2×1×1 perovskite, wurtzite orthohexagonal and 2×2×1, a mixed site, doped cells), the Hermite basis, skipping a large cell with one vacancy; Wyckoff multiplicity in supercells; the grid moving with strain and staying with a supercell; the command line. clippy and rustfmt are clean.
  - **Tried by hand (2026-12-07):** on rutile: the 2×2×1 preview box and Apply; a 32×32×3 supercell (Apply disabled with a warning at the next step, which would exceed the limit); P4₂/mnm and 49,152 operations in Summary/Symmetry; in Doping: All O, Vacancy, Preview ("1 of 12,288 atoms would change"), Apply; Ctrl+Z; Reduce › Primitive (6 atoms, P4₂/mnm, 16 operations; Keep symmetry comes back); Strain a +2 % → Pnnm (58); in a 4×4×4 supercell, All Ti, 8 atoms, Nb from the periodic table, Spread, New tab ("untitled — Substitute 8 Ti with Nb"); the Matrix presets. Found and fixed:
    - Every Apply froze the interface on a large supercell (the symmetry search): fixed with `translations` (above).
    - A large cell with one vacancy was searched for seconds: the cost estimate and `TooSlow` (above).
    - The arrow in the "F → P" and "I → P" buttons was missing from the small button font (a box showed): preset names are in the monospace font.
  - **Decision changes:**
    - With a fractional matrix, a mismatched atom count is refused instead of warned about (the structure doesn't repeat with those translations).
    - The POSCAR writer keeps the atom order (a 5a test); *Sort atoms by element* (and `--sort-atoms`) was added so blocks aren't split after doping.
    - The grid rule is "did the atoms keep their fractional coordinates" instead of "cell scale": strain takes the grid along, supercells and basis changes don't (also on undo and redo).
    - A pre-step and a cost limit for the symmetry search (not in the plan; because of freezes found when trying by hand).
  - **Known limits:**
    - Spread with many dopants is O(k · cell) (the farthest cell is scanned at each step): 6,161 O vacancies among 205,379 Ti in ≈0.9 s.
    - In very skewed cells the nearest image Spread finds through the wrapped fractional difference is approximate.
    - Standard cells drop per-atom columns (fixing, forces…) and U_aniso; labels are given again.
    - Reduce › Primitive/Conventional don't show the new cell before applying (only a description); Niggli does.
    - The strain and supercell fields keep their values after Apply; applying again compounds the effect.
    - No symmetry search in large nearly-repeating cells (supercells with a few defects; from ≈2,500 atoms in rutile with one vacancy); ANALYSIS_LIMIT (20,000 atoms) stayed the same, because a supercell's operation list grows with the number of translations.
    - Assigning a space group to a large P1 structure is O(n²) (from 5a).
- **Approval (2026-12-07):** Phase 5b was approved. It was committed locally; at the user's request it was not pushed that day. It was pushed with 5c on 2026-12-08 and released in v0.2.0.
- **Phase 5c decisions (2026-12-07, after the 5b approval):**
  - *The user's decisions:*
    - A mixed layout: two new tabs in the Transform window, **Slab** and **Interface** (preview box, Apply / New tab). Adsorption is a new **Adsorb** tool in edit mode: sites are marked in 3D, a molecule is put on the clicked site and fine-tuned with the gizmo.
    - Slab: thickness as a layer count or a minimum in Å; all distinct terminations listed with their compositions and chosen with a preview; a symmetric slab if wanted (the same plane on both faces); a dipole warning for polar surfaces; (hkl), and four-index notation for hexagonal; vacuum in Å.
    - Heterostructure: the result is one structure; a sorted list of ZSL candidates (atom count, area, strain %, angle). By default the substrate stays fixed and the film is strained; if wanted the substrate is strained or both share it. Interlayer distance and vacuum in Å.
    - Adsorbates: a catalysis list of about 25 species, and molecules from open tabs or files.
    - Three small items from 5b in 5c: a preview box for Reduce › Primitive/Conventional; the strain and supercell fields reset after Apply; standard cells (and slabs) carry per-atom columns and U_aniso and keep labels where possible.
    - Fixing: "fix the bottom N layers" in the Slab tab; also "atoms below z = … Å" in *Edit › Select*, followed by 5a's Fix.
    - Scope: 5c in one piece (no 5d); Phase 5 ends with the TiO₂(110) workflow demo.
  - *My decisions (5c):*
    - **Slab** (a new `surface` module in the core):
      - Miller indices refer to the structure's current cell. In four-index notation i = −(h + k) is checked and dropped; indices are reduced to the smallest integers.
      - Oriented unit cell: two in-plane lattice vectors with integer coefficients (Bezout coefficients), the third chosen so the determinant is 1. The in-plane basis is reduced with Lagrange (γ ≥ 90°); integer in-plane multiples are subtracted from the third vector to bring it as close as possible to the normal; the basis is right-handed. The cell is built with 5b's `cell::changed`, so columns are carried.
      - Planes: atoms are clustered by their height along the normal with a 0.1 Å tolerance (periodic). Terminations: a cut through the middle of each gap between planes; cuts with the same plane sequence (composition and spacing) are deduplicated. The name comes from the compositions of the top and bottom planes; stoichiometric ones are marked.
      - A slab is n layers (n · d_hkl) stacked. The new lattice in a standard orientation: a′ along the x axis, the surface normal along z; c = (n · d + vacuum) · n̂. The slab is centered in the box by default, at the bottom if wanted. The tab also has an in-plane supercell (a × b).
      - Symmetric slab: planes are trimmed from the top until the top plane has the same composition as the bottom one (at most one layer); if stoichiometry breaks, the window says so.
      - Dipole: if the oxidation states of all atoms are known, the slab's dipole along the normal is written in e·Å; if not, and the two faces differ in composition, a "may be polar" warning.
      - The result is P1; site labels stay as atom groups (as in 5b's supercells). The Symmetry panel finds the 3D space group by itself (no layer group).
      - Fix the bottom N layers: a layer is the same unit as in the thickness (one d_hkl repeat); through the `selective_dynamics` column.
      - Preview: the slab's box in 3D, dashed in the structure's own frame (as in 5b); atom count, thickness, area and terminations in the window.
    - **Heterostructure** (ZSL; Zur and McGill):
      - The substrate is the active tab, the film another open tab; the a–b plane of both is used (make slabs first).
      - Search: area multiples up to a largest area (400 Å² by default), with an area-ratio pre-filter. For each area multiple, 2D Hermite-form superlattices reduced with Lagrange; matching within 3 % in length and 1° in angle, also trying the equivalents of the reduced basis. Sorted by area first, then strain.
      - Building: two supercells through `cell::changed` (a 3×3 integer matrix, c unchanged). The target in-plane lattice is the substrate's, the film's or their average; atoms keep their in-plane fractions and heights. Stack: substrate, interlayer distance (from the top substrate atom to the bottom film atom), film, vacuum. Clashing film labels are renamed through `next_label`; columns merge.
    - **Adsorption sites:**
      - Top surface: the top atoms below the largest gap (vacuum) along the normal; surface atoms are within a given depth from the very top (1 Å by default, changeable in the panel).
      - Top sites above atoms. Bridge sites at the edge midpoints of a periodic Delaunay triangulation, hollow sites at the triangles' centroids (Bowyer–Watson on 3 × 3 copies, keeping those in the home cell). A hollow with a subsurface atom below is hcp, otherwise fcc.
      - Equivalent sites are deduplicated by a local environment signature (kind, neighboring elements, distances rounded to 0.1 Å).
      - Height from covalent radii: z_atom + d at top sites; √(d² − r²) at bridge and hollow sites (r is the horizontal distance). Changeable in the panel.
      - Limit: about 1,000 surface atoms (no site search on larger surfaces, as it says).
    - **Adsorbates:**
      - Templates in the core: the binding atom at the origin, the molecule along +z. List: H, O, N, C, OH, H₂O, O₂, H₂, N₂, CO (C down), CO₂ (O down, end-on), NO, NH₃, NH₂, NH, CH₄ (H down), CH₃, CH₂, CH, CH₃OH (O down), OCH₃, OOH, COOH (C), CHO (C), HCOO (O, bidentate), C₂H₄ (flat).
      - A molecule from an open tab or a file: the binding atom is chosen; "up" points from the binding atom to the center of mass. Rotation about the normal in degrees.
      - Adding brings a structure with a space group down to P1 first; the added atoms stay selected (fine-tuned with Move and Turn); it can be undone.
    - **Columns in standard cells:**
      - With moyo's `std_linear` and `std_origin_shift` (x_std = P⁻¹ (x − p)) each new atom is mapped to an atom of the input; columns and the label come from it. If the pre-step used the primitive cell (5b's `translations`), the transformation is combined with it.
      - U_aniso is converted to Cartesian (U_cart = A N U Nᵀ Aᵀ), rotated with moyo's `std_rotation_matrix` and converted back to the new cell.
      - Labels: if the atoms of an orbit come from a single site of the input, that label; otherwise `next_label`.
    - **Transform window:** after Apply, the supercell returns to 1 × 1 × 1, strain to zero and the matrix to identity. When Reduce › Primitive/Conventional is chosen, the new cell is drawn as a box in the input's frame (A · P, origin p).
    - **Edit › Select › Below Height…:** selects atoms below a z (Å) value; then Fix.
    - **Command line:** `--slab H,K,L` (or `H,K,I,L`), `--layers N` or `--thickness Å`, `--vacuum Å`, `--termination N`, `--same-faces`, `--at-bottom`, `--fix-bottom N`; `--interface FILM`, `--interface-match N`, `--interface-gap Å`, `--interface-strain film|substrate|both`, `--max-area Å²`; `--adsorb MOL[@top|bridge|hollow|fcc|hcp[:N]]`, `--adsorb-height Å`, `--adsorb-turn degrees`; `--select-below Å`. Order: reduce, transform, slab, supercell, strain, doping, heterostructure, adsorption, fixing, sorting, saving.
    - **Project:** no new record; slabs, heterostructures and adsorption go into the project as edits through 5a's native record.
    - **Targets:** making a 1M-atom slab in under 0.5 s (core, display excluded); a ZSL search (400 Å²) in under 50 ms; finding sites on 1,000 surface atoms in under 20 ms.
- **Phase 5c results (2026-12-08):**
  - **Core** (`mergen3d-core`):
    - `surface` (new): `parse_miller` (three or four indices; `110`, `1,1,0`, `1-10`), the oriented unit cell (Bezout, Lagrange, right-handed), planes (0.1 Å), terminations (one if the spacings agree within 0.05 Å), `SurfaceCut::slab` and `make_slab`. `Slab` gives atoms, layers, planes, thickness, vacuum, area, both faces, the trimmed plane, fixed atoms, stoichiometry and dipole.
    - `interface` (new): `find_matches` (ZSL; each match carries its 2×2 mapping matrix; sorted by area, matches whose rounded mapping was seen before are dropped: they are supercells of a smaller match), `build_interface`, `make_interface`; the strain taken by the film and by the substrate separately.
    - `adsorption` (new): the surface frame (the widest gap ≥ 3 Å is the vacuum), surface depth, atoms closer than 0.3 Å seen from above as one point, periodic Delaunay, a triangle with a subsurface atom within 0.6 Å is hcp, triangles on the same circle make a four-fold hollow, bridges longer than 1.5 times the nearest distance count as gaps; classes by a 3.5 Å shell signature. 26 ready molecules (`ADSORBATES`), `Adsorbate::from_structure`, `adsorb`. Added atoms are marked by an `adsorbate` column; the site search leaves them out at every step (vacuum, top, surface, hcp check, shell).
    - `build`: `space_group_sites` (new sites traced to atoms of the input; label, columns and displacement from there), `u_cartesian` and `u_in_cell`. `cell::changed` now converts U_aniso to the new cell (it copied it as is before; harmless for supercells, wrong for skewed matrices).
  - **Symmetry:** `standardized` traces each new atom to the input atom through moyo's transformation (combined with the primitive cell when one was found first): labels are kept (split sites are renumbered), columns come along, U_aniso rotates. `standard_outline`: the origin and edges of the standard cell in the input's frame for the Reduce preview (x_input = B (P x_std + p); B is the primitive basis or the identity).
  - **App:**
    - `ui::surfaces` (new): the Slab and Interface tabs; the cut is cached by hkl, the preview by SlabSpec (up to 200,000 atoms), the matches by the (film, options) pair. After an in-place Apply the Miller field empties (so it doesn't preview a slab of the slab) and the view fits the new structure.
    - `ui::adsorb` and `app::surfaces` (new): the Adsorb tool, site markers (top a circle, bridge a bar, fcc and hcp triangles pointing opposite ways, four-fold hollow a square), class colors and a legend, a badge on hover (the atom card hidden meanwhile), adding and selecting on click; the molecule panel (ready or from a tab, binding atom, height, rotation, depth).
    - *Select › Below Height*; five tabs in the Transform window, the Reduce preview (box, space group, atom count), fields reset after Apply.
    - A window opened from the command line now fits the edited structure, and `--zoom`, `--along`, `--normal` apply to it (before, the view followed the structure before the edits and `--zoom` was overridden by the animation). `--offscreen` warns when edits are given.
  - **Command line:** `--slab`, `--layers`, `--thickness`, `--termination`, `--same-faces`, `--at-bottom`, `--fix-bottom`, `--vacuum`; `--interface`, `--interface-match`, `--interface-gap`, `--interface-strain`, `--max-area`, `--match-tolerance` (%); `--adsorb MOL[@SITE[:N]]`, `--adsorb-height`, `--adsorb-turn`; `--select-below`. Terminations, matches and site classes are printed. Example: `rutile.cif --slab 110 --layers 4 --fix-bottom 2 --supercell 3x2x1 --adsorb CO@top:3 --save-structure x.vasp` → 146 atoms, 72 fixed, POSCAR `Ti O C O / 48 96 1 1`.
  - **Measurements** (reference machine, timing tests on their own):

    | Job | Size | Time |
    |---|---|---|
    | Making a slab (core) | 1,000,000 atoms | ≈ 14 ms (target 0.5 s ✔) |
    | ZSL search, 400 Å² | graphene / hBN | 1.1–2.2 ms (target 50 ms ✔) |
    | Finding and classifying sites | 960 surface atoms | ≈ 15 ms (target 20 ms ✔; 21.9 ms alongside the other timing tests) |
    | hBN / graphene, 0.5 % tolerance | 27 : 28 cells, 110 atoms | −0.09 % strain |

  - **Tests:** 413 tests pass in total (381 in 5b), 10 with `--ignored` (timings). New: Miller notations, unimodularity of the oriented cell and the rise by one spacing, the hexagonal basal plane, the three planes and three terminations of rutile (110), orientation, centering and stoichiometry, zero vacuum, the polarity of NaCl (111) and Same faces, fcc (111) and thickness in Å, columns and fixed layers, At bottom, undo, U_aniso rotating in a slab; identical faces 1:1 (once), graphene/hBN strain, a hexagon on a square, stacking order, clashing labels, rotation; fcc (111) and (100) sites, no surface inside a bulk, template orientation, a molecule from a file, CO on Pt and undo, sites unchanged after molecules are added, hollow heights, rutile (110) sites; labels, columns and U_aniso in standard cells, tracing a large supercell through the primitive cell, the standard cell outline; the command line. clippy and rustfmt are clean.
  - **Tried by hand (2026-12-07/08):** the Slab tab on rutile ((100) and (110) presets, terminations, 2× copies, 2 fixed layers → a 48-atom preview, 24 fixed, Apply, the view fits); the Adsorb tool (48 sites, 11 classes, badge, CO on click, C–O 1.13 Å, selected with the gizmo); the Interface tab (film list, candidate table, frame); the TiO₂(110) + CO workflow on the command line, Same faces and At bottom, hBN/graphene. Found and fixed:
    - After CO was added, sites were searched on top of the molecule (only 2 sites): the `adsorbate` column and leaving it out.
    - After an in-place Apply the Slab tab previewed a slab of the slab: the Miller field empties, with a short note in the empty field.
    - The ZSL list filled with n:n multiples of 1:1: deduplication by the mapping matrix.
    - The view stayed empty after a slab: the view fits after an in-place slab and heterostructure.
    - The site badge overlapped the atom card: the card hides while over a site.
    - For the gallery image, the view was cropped after a supercell on the command line: the framing fix above.
  - **Decision changes:**
    - The surface depth default is 1.5 Å, not 1 Å: on rutile (110) the bridging O row is more than 1 Å above the Ti and the in-plane O; this way the Ti count as surface too (changeable in the panel and with `--adsorb`).
    - On the command line edits apply in the order they are written, not in a fixed order (as in 5a–5b); the example's `--slab … --supercell 3x2x1` makes the slab first, then the in-plane copies.
    - The `adsorbate` column was not in the plan (because of a bug found when trying by hand); it is saved with the structure (a column in extXYZ, in the native record in projects).
    - The four-fold hollow became a kind of its own (instead of two fcc/hcp triangles on square surfaces).
    - `--match-tolerance` (percent) and the `--offscreen` warning were added.
  - **Known limits:** marked [5c] in §0.4 (adsorption one at a time and only on the top face, a 1,000 surface-atom limit; the dipole needs oxidation states; both sides of a heterostructure must be slabs, no lateral shift scan; edits were not applied with `--offscreen` — solved in the v0.2 hardening round).
- **Approval (2026-12-08):** Phase 5c was approved; this completed Phase 5. It was committed locally (`1da62f7`). At the user's request it was pushed to GitHub with 5b the same day; the v0.2.0 (Phases 4–5) tag and GitHub release were published.

### Phase 6 — Scientific analysis
- Symmetry panel, diffraction (XRD/neutron/SAED + experimental overlay), Wulff morphology, geometry and coordination analyses
- Bader analysis (moved from Phase 4c)
- Plots (`egui_plot` or our own drawing; a new dependency is asked about); SVG/PDF export of plots
- **Done when:** XRD peak positions and intensities match reference software (VESTA, pymatgen).
- **Phase 6 decisions (2026-12-08, after the approval of the hardening round):**
  - *The user's decisions (all the recommended option):*
    - The phase goes in three parts with interim approvals: **6a** diffraction and the plotting infrastructure; **6b** structure analysis (coordination, BVS and oxidation states, distortion, ECoN, partial RDF) and Wulff; **6c** Bader, the symmetry panel and the deferred robustness work. XRD, the done criterion, first.
    - Plots are our own drawing (egui_plot is not added): the 2D map's axis code moves to a shared module, and the same model draws on screen and to files.
    - Export: SVG, PDF (our own small vector writer, no new dependency), PNG, CSV.
    - Layout: tabs in the bottom panel (DIFFRACTION; one more for structure analysis in 6b); the Analysis menu opens them, settings live inside the tab.
    - Experimental patterns: xy, xye, csv (.xrdml, Bruker .raw and GSAS not for now).
    - In XRD, on top of the basic physics, thermal factors from the file's B/U and the Kα2 doublet. Preferred orientation and anomalous scattering not for now.
    - Validation with pymatgen: when the 6a tests are reached it is installed in a separate virtual environment in the scratchpad (≈150 MB from PyPI; permission given by this decision); reference peak lists go into the repository as small text files. *(The install took 587 MB; the user was told. The environment is in the scratchpad, not in the repository.)*
  - *My decisions (6a, to be detailed while building):*
    - Computations in a new `analysis` crate (depending on `core` and `symmetry`, no interface code).
    - Reflections are found by computing every (hkl) inside the sphere one by one and merging those with the same d and |F|: multiplicity is not derived from symmetry, so it is right for every structure, P1 included. *(Changed in practice: the intensity is already the sum over every reflection, so it doesn't depend on symmetry; families are orbits under the space group's rotations and their inverses (the Laue group), because separate families that happen to share d and |F| ({511} and {333} in cubic) must be listed separately. Without rotations it falls back to equal |F|².)*
    - Anode presets Cu, Mo, Co, Fe, Cr, Ag (Kα1, Kα2); no doublet for a free λ. Lorentz-polarization without a monochromator, (1 + cos²2θ) / (sin²θ cos θ); Lorentz only for neutrons.
    - Peak profile pseudo-Voigt; FWHM fixed or Caglioti (U, V, W).
    - The source and license of the form-factor and scattering-length tables are chosen before building and written here; the same source as pymatgen is preferred so they match. *(Chosen: pymatgen's data files (MIT). For X-rays, Doyle & Turner (1968) four-Gaussian fits of electron scattering factors (De Graef & McHenry's table, Z = 1–98); for neutrons, Sears (1992) coherent scattering lengths (NIST). `tables.rs` was generated by a script; its header names the sources and pymatgen's license.)*
    - Kinematic SAED: zeroth-order Laue zone, electron form factors from X-ray factors through Mott–Bethe, accelerating voltage (200 kV by default) and camera length. *(The other way round in practice: the table already gives electron factors; X-ray factors come from them through Mott–Bethe, f = Z − 41.78214 s² Σ aᵢ exp(−bᵢ s²), as in pymatgen.)*
    - Magnetic neutron scattering (from mCIF moments) is outside Phase 6; later if wanted.
- **Phase 6a results (2026-12-08):**
  - **Analysis** (`mergen3d-analysis`, new; depends on `core`, `glam`, `rayon`, `thiserror`):
    - `scattering` and `tables`: Mott–Bethe constant 41.78214 Å⁻²; s = sinθ/λ = |g|/2; no data for dummy atoms and Z = 0, which are left out of the pattern and named.
    - `diffraction`: reflections in the |g| ≤ 2/λ sphere, half space and Friedel mates, |h| ≤ g_max |a|; a work limit of atoms × reflections ≤ 2·10⁹ (error beyond it). F = Σ f(s) · occupancy · exp(−B s²) · exp(2πi h·r), parallel with rayon. Peaks merge within 10⁻⁷ relative |g|; families are Laue orbits, the representative is the one with the most non-negative indices; the largest peak is 100, below 10⁻³ is dropped. LP (1 + cos²2θ)/(sin²θ cosθ), Lorentz only for neutrons. Kα2 ratio 0.5, I₂ = I₁ · 0.5 · LP(θ₂)/LP(θ₁). Hexagonal axes (γ = 120°, a = b) with four indices.
    - `profile`: unit-area pseudo-Voigt, a ±60 FWHM reach, at most 200,000 points, the curve scaled so its highest point is 100; fixed or Caglioti width (at least 10⁻⁴°).
    - `saed`: the plane hu + kv + lw = 0, relativistic λ (0.025079 Å at 200 kV), λL, x toward the nearest strong spot, y = zone × x; spots below 10⁻⁴ are dropped.
    - `measured`: comment and header lines, space/comma/semicolon separators, decimal commas, BOM, sorting; the third column is σ.
  - **App:**
    - `plot` (new): `Plot`, `Layer`, `Mark` (line, stick, disc, label) and `Frame`; the screen (egui), SVG, PDF and PNG implement the `Canvas` interface. PDF: Courier and Symbol (Greek letters), WinAnsi, its own xref table. PNG: max-coverage lines, the Hack font through `ab_glyph` (no new dependency: `ab_glyph` and `epaint_default_fonts` were already in the workspace, no new package in Cargo.lock), 3× scale, 300 dpi info. Files are 640 × 400 points in paper colors. `axis`: tick steps and text shared with the 2D map.
    - `diffraction` (model) and `ui::diffraction`: one background job when the inputs (`Inputs`) or the structure change; a settings column (236 px) and the content; POWDER (curve, sticks, Bragg ticks, hkl of the 40 strongest peaks, measured pattern, legend), TABLE (virtual rows, Copy), ELECTRON (disc area by intensity, labels of inner spots). Spot size and labels follow the pixel distance between spots (no labels in a short panel, spots shrink); the default width is such that the long side barely exceeds the reach.
    - `Scene` carries the space group's rotations (from files, in new and edited structures; none when phases are merged).
    - Analysis menu: *Powder Diffraction Pattern…* and *Electron Diffraction…* enabled for crystals; *Crystal Shape (Wulff)…* points to 6b, *Symmetry…* to 6c.
  - **Command line:** `--diffraction cu|mo|co|fe|cr|ag|xray:λ|neutron:λ`, `--no-alpha2`, `--two-theta LO:HI`, `--no-thermal`, `--fwhm`, `--caglioti U,V,W`, `--eta`, `--step`, `--measured`; `--peaks`, `--pattern`, `--powder-plot`; `--zone`, `--voltage`, `--camera-length`, `--g-max`; `--spots`, `--saed-plot`. Files come from the structure after the edits, in the window and with `--offscreen`; in the window the options also set up the panel. The time and peak count are printed.
  - **Measurements** (reference machine, release):

    | Structure | Computation | Time |
    |---|---|---|
    | Calcite (30 atoms), Cu, 5–90° | 1,230 reflections → 33 peaks | 1 ms |
    | Faujasite (832 atoms, a = 24.7 Å), Cu | 51,416 reflections → 162 peaks | 72 ms |
    | Faujasite, Mo | 525,270 reflections → 736 peaks | 788 ms |
    | Calcite 4 × 4 × 2 (960 atoms), Cu | 39,702 reflections → 33 peaks (same as the unit cell) | 63 ms |
    | Faujasite, SAED [001] | 548 spots | 6 ms |

  - **Comparison with pymatgen:** for 31 structures (Si, NaCl, rutile, Si and NaCl with thermal factors, 26 COD structures: from P1 to cubic, hexagonal and rhombohedral axes, mixed and partial occupancy), with XRDCalculator and NDCalculator (2026.10.24), Cu (0–90°), neutrons at λ = 1.54 Å (10–120°) and Mo for five structures: 67 patterns, 11,384 peaks above 0.01 within 10⁻⁵° and 10⁻⁶ of the intensity. References and atoms (`*.ref`, `*.cell`) are in `crates/analysis/tests/pymatgen`; `tools/diffraction_reference.py` makes them again. The comparison doesn't depend on CIF reading: both programs get the same atom list.
  - **Tests:** 447 tests pass in total (418 in the hardening round), 11 with `--ignored`. New: scattering factors (X-rays start at the electron count and fall, negative neutron lengths), the reflections of diamond-structure Si and Kα2, NaCl's strong/weak order, thermal factors, neutrons, families without rotations falling back to equal amplitude, hexagonal four indices, bad input; pseudo-Voigt area and width, Caglioti, the curve's peaks; SAED (the 200 kV wavelength, the {220} net of Si [001], a zero zone); measured pattern formats and errors; the pymatgen comparison; axis ticks, Greek letters from Symbol in PDF and a valid xref, clipping in PNG and the Hack width; computing in the background once, labels of the strongest peaks; the command line. clippy and rustfmt are clean.
  - **Tried by hand (2026-12-08):** POWDER, TABLE and ELECTRON were opened on calcite in the window with computer use; command-line settings reaching the panel were confirmed with a window image. Found and fixed:
    - In TABLE a four-index hkl ran over the d column: the hkl column is now left-aligned.
    - In a short, wide panel the ELECTRON pattern was a small blot, spots and labels overlapping: spot size and labels now follow the pixel spacing, the default width follows the panel's aspect ratio.
    - *Plot…* was tried from the interface: the suggested name was `9007286_powder`; typing `.pdf` saved a PDF, the status line gave the path, and the file rendered correctly in Chromium's PDF viewer. *Peaks CSV…*, *Curve CSV…*, *CSV…* and *Open…* for a measured pattern were not tried from the interface; the same reading and writing code was tried from the command line.

- **Phase 6b decisions (2026-12-08, after 6a and the close buttons; two rounds of questions):**
  - *The user's decisions (all the recommended option):*
    - The Wulff shape lives in a new structure-analysis tab in the bottom panel (SITES · RDF · WULFF): a vector drawing turned with the mouse, faces painted in family colors, SVG/PDF/PNG through 6a's plot model; face area fractions and the weighted γ next to it. No separate document in the 3D view.
    - Oxidation states: from the file if present, otherwise guessed from BVS keeping charge neutrality (like pymatgen's BVAnalyzer); editable per element in the table.
    - BVS parameters: Brese–O'Keeffe from pymatgen's data files (MIT); R₀ for each pair from element parameters, b = 0.37 Å; the guess from ICSD statistics; compared with pymatgen.
    - Distortion: the classic measures (Baur index, quadratic elongation, bond-angle variance, ECoN and the weighted mean bond length, volume, shape name); no CShM.
    - Coordination from the bond rules (the same as the bonds and polyhedra in 3D); ECoN next to it as a measure independent of the rules.
    - Wulff surface energies: an (hkl) and γ table, expanded by Laue symmetry, J/m² or eV/Å², reading and writing CSV; results validated with pymatgen's WulffShape.
    - RDF: g(r) normalized by number density, chosen pairs and the total; Gaussian smoothing, r_max (10 Å by default), step; n(r) optional; an unnormalized distribution for molecules; CSV, SVG, PDF, PNG.
  - *My decisions (to be detailed while building):*
    - The tab is named ANALYSIS. Analysis menu: *Coordination & Bond Valence…* (SITES), *Radial Distribution…* (RDF), *Crystal Shape (Wulff)…* (WULFF).
    - Computations in `mergen3d-analysis`: `bond_valence` (tables generated by a script from pymatgen's `bvparam_1991.yaml` and `icsd_bv.yaml`, like 6a's `tables.rs`), `rdf`, `wulff`; bond-angle variance and ECoN on `geometry::Polyhedron`.
    - BVS from cation–anion pairs within 4 Å, independent of the bond rules (like pymatgen; the cutoff hardly matters because of the exponential decay, and long bonds the rules miss count too); the sign from electronegativity. The BVS shown uses the standard b = 0.37 Å. The oxidation-state guess uses pymatgen's own scale (b = 0.31 Å; the ICSD statistics were derived on this scale), grouping equivalent sites and searching the most probable charge-neutral assignment.
    - Wulff: half spaces at distance γ for each face family; the intersection is found through a (dual) convex hull, and faces, edges and areas from it. Filled polygons (`Mark::Polygon`) are added to the plot model for the drawing (screen, SVG, PDF, PNG).
    - Command line: `--sites` (CSV), `--rdf` (CSV), `--rdf-plot`, `--wulff` (an h k l γ list or CSV), `--wulff-plot`, `--wulff-table`; from the structure after the edits, as in 6a.

- **Phase 6b results (2026-12-09):**
  - **Analysis** (`mergen3d-analysis`; now also depends on `geometry`, and in tests on `symmetry` and `io`):
    - `bond_valence` and `bv_tables`: the tables were generated with `tools/bond_valence_tables.py` from pymatgen 2026.10.24's `bvparam_1991.yaml` and `icsd_bv.yaml` (sources and the MIT license in the header). R₀ for each pair from Brese & O'Keeffe's element parameters (r, c); tabulated pair values are not used (like pymatgen; Si–O 1.700 Å, Ti–O 1.814 Å). Pairs within 4 Å by pymatgen's rule: one of the two elements is on O'Keeffe–Brese's electronegative list (H, B, C, Si, N, P, As, Sb, O, S, Se, Te, F, Cl, Br, I), and the more electronegative one takes the valence as negative; weighted by occupancy, partially occupied alternative positions of the same site don't count each other. Totals shown use b = 0.37 Å; the guess uses pymatgen's scale b = 0.31 Å, distances × 1.015 for GGA. Guess: equivalent sites are grouped, probable states for each group come from ICSD statistics, and the most probable charge-neutral assignment is searched (like BVAnalyzer, also with partial occupancy).
    - `geometry::Polyhedron`: bond-angle variance (Robinson: 6 angles and 109.47° for a tetrahedron, the 12 smallest angles and 90° for an octahedron, divided by m − 1; none for other shapes) and ECoN with the weighted mean bond length (Hoppe, iterative; also as a free function).
    - `rdf`: for crystals (periodic in three directions) g_ab = V/(N_a N_b) × ordered pair count / shell volume, total Σ c_a c_b g_ab; occupancy weights atoms and pairs, atoms at the same spot are not counted. Pairs per Å for molecules and slabs. n(r) from the unsmoothed count; Gaussian smoothing (±4σ) applied to the counts; at most 200,000 points. Elements: cations first, then in file order. For the pairs, `core::bonds::fold_pairs` (new): with a cell list, each pair once even when the cutoff is longer than the cell, in parallel.
    - `wulff`: families expanded to planes by Laue operations (rotations and their inverses); a family that symmetry already produced from an earlier row keeps the first energy and is marked (`duplicate_of`); of parallel planes ((100) and (200)) the one with the lower γ bounds the shape. The convex hull of the n/γ dual points (`geometry::convex_hull`), each triangle a vertex; vertices merge within 10⁻⁷ of the extent. Measures as in pymatgen: area fractions, area-weighted γ, shape factor A/V^(2/3), anisotropy, the radius of the equal-volume sphere. A shape that doesn't close is an error. Energy files: space, comma, semicolon or tab; `#` comments; eV/Å² if the header contains "ev" (1 eV/Å² = 16.02176634 J/m²).
  - **App:**
    - `plot`: `Mark::Polygon` (screen, SVG `<polygon>`, PDF fill, a supersampled fill in PNG), `Plot.axes` (when off, no frame or ticks, a 12-point margin), a square file size of 520 × 480 points (`write_sized`); polygon layers show a filled square in the legend.
    - `analysis` (model): `AnalysisTab` (view, `Sites`, `RdfView`, `WulffView`); the structure's identity is its `Arc` address; sites and RDF in a background job like 6a and only for the view shown; Wulff synchronously (6 families and 50 faces for Ni in 0.3 ms). Site rows: neighbors from the bonds in 3D, only anions for cations in ionic structures; neighbors at the same spot merge; states from the file only if every site has one. The Wyckoff position comes from the Symmetry panel's rows (standard-cell multiplicity, in supercells too).
    - `ui::analysis`: segmented SITES · RDF · WULFF in the header, summary and export buttons; a settings column; the site table (horizontal scrolling, select on click, center in 3D on double click); the RDF plot (readout, zoom with the wheel, pan by dragging, reset on double click); the Wulff drawing (turned by dragging; a double click restores the first view: c up, a front left, b right, from a little above) and a 300 px result panel. Face labels only on faces turned less than 75° from the viewer and larger than 3 % of the drawing.
    - Utilities menu: *Coordination & Bond Valence…*, *Radial Distribution…* (when there are atoms) and the now enabled *Crystal Shape (Wulff)…* (for crystals). The menu has been named Utilities since 6a; "Analysis →" in the README and CHANGELOG was fixed (the "Analysis menu" in this plan is that menu).
  - **Command line:** `--sites`, `--gga`, `--rdf`, `--rdf-plot`, `--rdf-max`, `--rdf-step`, `--rdf-sigma`, `--rdf-pairs` (`Ti-O,O-O`), `--rdf-n`, `--wulff` (a file or `h,k,l,γ/…`), `--wulff-unit j|ev`, `--wulff-plot`, `--wulff-table`; `--tab analysis`. Files come from the structure after the edits, in the window and with `--offscreen` (the offscreen path wrote only diffraction in 6a; analysis was added); times are printed. In the window the options set up the panel and open it on the view they concern (Wulff, then RDF, then sites).
  - **Measurements** (reference machine, release):

    | Structure | Site table | RDF (10 Å) |
    |---|---|---|
    | Calcite (30 atoms, 6 partial) | < 1 ms | < 1 ms |
    | Faujasite (832 atoms, 10 partial) | 2 ms | 3 ms |
    | Calcite 4 × 4 × 2 (960 atoms) | 2 ms | 7 ms |
    | SrTiO₃ demo (8,640 atoms) | 10 ms | 16 ms |
    | Calcite 20 × 20 × 8 (96,000 atoms) | 137 ms | 148 ms |
    | SrTiO₃ 40³ (320,000 atoms) | 559 ms | 398 ms |

    Wulff: calcite with 4 families in 0.1 ms, Ni with 6 families (50 faces) in 0.3 ms.
  - **Comparison with pymatgen:**
    - BVS and oxidation states: the 60 smallest COD structures of the corpus (≤ 120 atoms, with anions, excluding overfull sites pymatgen rejects), with the same atom list (`*.cell`) and pymatgen's equivalent-site groups for both programs. Totals (b = 0.31 Å) within 10⁻⁶; the same states for 1,250 atoms in 48 structures, 12 structures rejected by both. References are in `crates/analysis/tests/bond_valence`; `tools/bond_valence_reference.py` makes them again.
    - Wulff: 9 crystals (Fm-3m, Im-3m, I4/mmm, P4/nmm, P6₃/mmc, P6/mmm, Pmmm, Cmcm, C2/m), 4–9 families; volume, area, weighted γ, shape factor, anisotropy, radius and vertex count within 10⁻⁸ relative, area fractions within 10⁻⁸. pymatgen applies symmetry through the lattice's holohedry; in the test crystals the Laue group equals the holohedry. `tools/wulff_reference.py`.
  - **Tests:** 489 tests pass in total (452 with the close buttons), 12 with `--ignored`. New: an angle variance of 0 and an ECoN of 6 for regular shapes, 400/11 for a sheared octahedron, long bonds counting less than 1; R₀ from element parameters, sums and states in SrTiO₃, one state per element on mixed sites, naming elements without parameters; fcc shells (12, 6, 24, 12, 24) and the first peak's area, g(r) going to 1 far away, NaCl partials and the total, mixed Na/K occupancy, a water molecule, smoothing preserving the area, bad settings, CSV; `fold_pairs` matching brute force at a long cutoff; a cube, an octahedron, a truncated cube, a hexagonal prism without symmetry, repeated and parallel families, shapes that don't close, energy files; the pymatgen comparisons; PNG polygon fill; perovskite sites, file states taking priority, one row per site, the standard Wyckoff position in a supercell; the RDF plot's curves; the legend moving to the corner with less data and splitting into columns when it doesn't fit, segment–rectangle intersection; low-index families and the front faces of the Wulff drawing; the command line and view choice. clippy (`-D warnings`) and rustfmt are clean.
  - **Tried with the command line and window images (2026-12-09):** files and images on calcite, spinel, faujasite, Ni and the SrTiO₃ demo; SITES (calcite) and WULFF (Ni) with `--window-shot`. Found and fixed:
    - The Wyckoff column of the site table wrote the atom count in the cell instead of the letter ("192b" in calcite 4 × 4 × 2; only the count in a structure without letters): now the standard-cell position from the Symmetry panel ("6b"), empty without a letter.
    - In the Wulff drawing, labels of thin faces seen edge-on spilled onto neighboring faces: labels only on large enough faces turned toward the viewer.
    - The first view was from the +a, −b side (the description said "between a and b"): a front left, b right.
    - In the result panel the (hkl) text was written with inner spaces like "(100   )".
    - `--offscreen` didn't write the analysis files; `--tab analysis` was refused.
  - **Tried by hand (2026-12-09):** in the window, on calcite, with computer use: the Utilities menu's three new items; selecting a row in SITES (Ca's six bonds in the settings column) and a double click centering the 3D view on the site; the GGA box (by design it affects only the guess, not the totals); +3 by hand for Ca (orange, ΔV −0.58, GII 0.272 → 0.325); g(r) and n(r) in RDF; *Low-index* in WULFF (6 families, 30 faces), turning with the mouse, lowering the (001) energy to 0.8 moving its area fraction from 25.7 % to 32.2 %; enlarging the bottom panel by dragging. Found and fixed:
    - The plot legend had no background and was always at the top right: the n(r) curves rose to the top right and overlapped it; in a short panel a 9-row legend overflowed the plot area onto the axis labels. The legend is now a box with a background and a frame, in the top corner crossed by fewer data pieces (line segments, sticks, discs, labels, polygon edges), the right one on a tie; it splits into columns when it doesn't fit. The same on screen and in files; `analysis-rdf.png` and `analysis-wulff.png` were made again (the powder pattern has no legend, unchanged).
    - The *Plot…*, *CSV…*, *Energies CSV…* and *Open…* file dialogs were not tried from the interface (the same dialog code was tried in 6a); the same writing code was tried from the command line.
  - **Notes:**
    - In COD 1540775 (MgAl₂O₄, origin 1) the O position is u = 0.361; Mg–O comes out at 1.55 Å and Mg's BVS at 6.9. It is the file's value, not the reader's (in real spinel u ≈ 0.387, Mg–O 1.91 Å); pymatgen gives the same result.
    - Because of pymatgen's pair rule, in aluminosilicates Si also gives valence to neighboring Al and Na: in faujasite Si is 4.29 and Al 4.16 (4.97 and 3.81 with Si–O and Al–O alone). In faujasite-Na the Na occupancies (0.97, 0.93, 0.16, 0.18) allow no integer charge-neutral assignment, so states are not guessed; they can be given by hand.
    - On 2026-12-09 the session was cut while `cargo fmt` was writing; `analysis/rdf.rs`, `analysis/wulff.rs` and `bench.rs` were left full of NUL bytes. `bench.rs` was restored from git, the other two were written again.

- **Phase 6c decisions (2026-12-09, after 6b was approved and pushed to GitHub; two rounds of questions):**
  - *Set aside (2026-12-09):* when building was about to start, it turned out that the Henkelman group's `bader` program has no Windows build (only Linux and Mac binaries and the Fortran source), and the machine has neither WSL nor a Fortran compiler. Asked about the validation path, the user set all of 6c aside for now ("keep the computation and analysis side from growing"). No code was written; the decisions below hold if it is taken up again.
  - *The user's decisions (all chosen ones the recommended option):*
    - Bader: the near-grid method (the Henkelman group's default, with lattice bias corrected). Validation with the group's `bader` program: the program is downloaded into the scratchpad (permission given by this decision), the charges of both programs are compared on synthetic CHGCARs, reference tables go into the repository, tests run without `bader`.
    - Bader inputs: regions from a chosen reference field (for VASP, AECCAR0 + AECCAR2, with the existing formula tool); electron counts and spin moments from the open fields. For net charges, the ZVAL values of the POTCAR next to the file, otherwise a valence entered per element.
    - Bader display: a BADER view in the ANALYSIS tab. A table (electrons, net charge, moment, volume, shortest distance to the surface, a vacuum row), CSV and the command line; in 3D atoms can be colored by charge, and the Bader region of the selected atoms is drawn as a surface.
    - Symmetry: length (Å) and angle (°) tolerances, searching again, an equivalent-atom list and standardization buttons in the existing SYMMETRY tab. The chosen tolerance goes to every use of the structure's symmetry (Wyckoff, editing with symmetry, diffraction families, Wulff, sites); it is written to the project and to `--symprec`. A cancelable background search for large structures (the 20,000-atom limit, `TooSlow`).
    - Symmetry extras: the magnetic space group (with moyo when there are moments; UNI/BNS number, operations with time reversal; moments that break site symmetry are warned about) and layer groups for slabs (80 layer groups, Wyckoff positions). *Symmetrizing (pulling positions to the exact symmetry of the group found) was not chosen; it is not in 6c.*
    - Memory guard: a memory estimate from atom and bond counts before boundaries, supercells and copies are built. A job over about 60 % of free RAM is not done and the reason is given (on the command line too). No new crate (the Windows API, /proc/meminfo on Linux).
    - Selection and hidden atoms: atoms are recognized by site and cell translation; when the boundary or a bond rule changes, those still present stay selected or hidden, and newly appearing copies are not selected.
    - The Slab window's dipole: when the file has no states, 6b's BVS guess is used and the window says so; if no guess is possible, today's warning.
  - *My decisions (to be detailed while building):*
    - The Bader computation in `mergen3d-analysis` (`bader`): the steepest-ascent path per grid point with the near-grid correction vector (Tang, Sanville and Henkelman 2009), reassigning edge points, periodic boundaries. The vacuum threshold like `bader`'s default. Maxima are tied to the nearest atom; maxima without an atom (non-nuclear attractors) get their own row. The computation runs in the background and can be canceled; its time is to be measured on a 300³ grid.
    - Region surfaces: a mask field is made from the regions of the selected atoms and drawn through the existing GPU isosurface path.
    - Only the `TITEL` and `ZVAL` lines are read from POTCAR. POTCAR itself goes into neither the repository nor the project (license); tests use small fake files carrying only these lines.
    - The symmetry tolerance is per structure in `Scene`; the angle tolerance goes to moyo's `AngleTolerance::Radian`. Defaults as today: 0.01 Å and moyo's default angle.
    - Magnetic groups: a collinear search if the moments lie along one axis, otherwise non-collinear; `mag_symprec` from the length tolerance. Layer groups only for structures with vacuum along c (5c's slabs and structures with a vacuum gap).
    - Validation: magnetic and layer groups against spglib (the one that comes with pymatgen); references in the repository, tests without spglib.
    - Command line: `--bader` (CSV), `--bader-reference`, `--valence`, `--symprec`, `--angle-tolerance`; `--tab symmetry`.

### Phase 7 — Time series and animation *(Phase 8 until 2026-12-09)*
- Trajectory model (streaming from disk through a frame index + memory mapping); XDATCAR, LAMMPS, multi-frame extXYZ
- Timeline, playback, interpolation, NEB; phonon and vibrational modes (phonopy; OUTCAR, Gaussian and ORCA frequencies through Phase 8's readers)
- Camera keyframes; video export
- **Done when:** a 1M-atom trajectory with thousands of frames plays smoothly and exports to video.
- **Phase 7 decisions (2026-12-12, two rounds of questions):**
  - *The user's decisions (all the recommended option):*
    - Three parts with interim approvals: **7a** the trajectory model and readers (XDATCAR, LAMMPS dump and data, multi-frame XYZ/extXYZ, NEB folders), playback, interpolation, PBC unwrapping and trails; **7b** video export and camera keyframes (the done criterion closes here); **7c** phonon and vibrational modes from phonopy.
    - Large trajectories stream from disk: a frame index is built in the background when the file opens (the first frame shows at once); the file is memory-mapped (`memmap2`, already in Cargo.lock through the font libraries, so no new package) *(changed while building: positional reads instead, because mapping needs `unsafe`; see "Phase 7a results")*; frames are decoded ahead in the playback direction, in parallel, into a small RAM buffer. If text decoding can't reach the target at 1M atoms, a binary cache is asked about then.
    - Bonds are found again for every frame, in the background as frames are decoded (polyhedra and hydrogen bonds follow the frame); a "keep the first frame's bonds" option for speed.
    - Playback controls in a thin strip under the 3D view, shown only while a trajectory is open: play/pause, frame step, slider, speed, loop and back-and-forth, frame number and time (fs). Shortcuts must not clash with existing keys.
    - Projects store the trajectory's path, the current frame and the playback settings; the trajectory is not embedded. ZIP64 is added anyway, so volumes over 4 GiB can be saved (closes the §0.4 item).
    - LAMMPS types to elements: the dump's element column if present; otherwise from the masses in the data file next to it; otherwise a type → element table asked for on opening; `--lammps-types 1=Ti,2=O` on the command line.
    - Formats: only the planned ones (no multi-model PDB, AXSF, DCD or XTC).
    - Atoms stay in the cell as in the file by default; *Unwrap* follows continuous paths by the shortest displacement between frames. Trails for the selected atoms, over the last N frames, in the atom's color, fading into the past.
  - *My decisions (7a, to be detailed while building):*
    - All frames of a trajectory have the same atoms in the same order (fixed topology); a frame with a different atom count is an error that names it. The cell may change per frame (NPT runs: XDATCAR with repeated headers, LAMMPS boxes).
    - Time: from the file where it has one (LAMMPS timestep, extXYZ `time=`), otherwise frame number × a time step entered in fs (0 = frames only). *(As built: the file's step × Δt in fs per step, else the frame × Δt; extXYZ `time=` is not read yet, §0.4.)*
    - Interpolation is linear between neighbouring frames by the shortest displacement, off by default; it smooths slow playback.
    - Unwrapping: LAMMPS image flags or unwrapped columns when present; otherwise image counts are accumulated frame by frame in a background pass and kept at checkpoints, so jumping to a frame needs only the frames since the last checkpoint.
    - NEB: *Open NEB Folder…* in the File menu (and a folder on the command line) reads the numbered subfolders 00, 01, … (CONTCAR if present and not empty, otherwise POSCAR) as the frames of one trajectory.
    - Command line: `--frame`, `--play`, `--fps`, `--dt`, `--unwrap`, `--trail`, `--lammps-types`; benchmarks measure the decoding speed and playback FPS.
- **Phase 7a results (2026-12-12):**
  - **Reading** (`mergen3d-io`):
    - `trajectory`: `Trajectory::open` reads the header and the first frame (a whole `Structure`, keeping only columns that don't change along a run); `index(&cancel)` finds every frame's byte span in one pass (a damaged frame ends the trajectory before it, with a note); `frame(i)` reads the span with positional reads (4 MB pieces in parallel) and decodes it. Decoding splits the bytes at line ends, checks UTF-8 and parses rows in parallel; coordinates use a Clinger fast path (at most 15 digits, no exponent; otherwise the standard parser). Gzip, xz, bzip2 and zstd trajectories are decompressed into memory.
    - XDATCAR (`xdatcar`): fixed-cell and NPT runs (the header repeated before each block); the configuration number is the step; `XdatcarWriter` writes them (used by the tests and the 1M benchmark). LAMMPS (`lammps`): dumps with `id type x y z`, scaled `xs`, unwrapped `xu`, image flags `ix iy iz`, an `element` column, orthogonal and triclinic boxes, atoms put back in `id` order; data files (`atomic`, `charge`, `full`, …) read and written as structures (`Format::LammpsData`). Multi-frame XYZ/extXYZ: a file of several frames opens as a trajectory, of one frame as before (with all its columns). NEB: the numbered subfolders 00, 01, … (CONTCAR if not empty, else POSCAR), read at once.
    - `zip`: ZIP64 (Zip64 extra fields for sizes and offsets over 4 GiB, the ZIP64 end record and locator; reading follows them); limits checked with checked arithmetic.
  - **App:**
    - `playback`: a worker thread (`Preparer`) behind a queue that a seek replaces, so the frame asked for comes first. Settings that change the drawing (unwrapping, steps between frames, *Keep bonds*, bond rules, boundary) start a new generation; older results are dropped. With *Keep bonds* the first frame of a generation is drawn in full and later frames only move the spheres (`Renderer::move_spheres`), made continuous to it by the shortest displacement. Unwrapping uses image flags when the file has them, otherwise image counts summed frame by frame with checkpoints (within 256 MB) and a background pass while idle. Steps between frames interpolate fractional coordinates by the shortest displacement and the lattice vectors linearly. Trails are offsets from the current position along a shortest-displacement chain back over N frames, for up to 2,000 atoms. Frames are asked ahead within 1 GiB (`atoms × 64 B`, or × 400 B when bonds are found; 1 to 16 frames). Frames are due one period after the last was due; a late frame does not hurry the next.
    - `ui::timeline`: the strip (34 px) with fixed places, so nothing moves under the pointer while the readouts change; the options popup; the LAMMPS types dialog. `app::trajectory`: starting and stopping playback per tab, showing prepared frames (the selection and hidden atoms kept by atom and image, or by the atom's first sphere if its image is gone), the panels refreshed once playback pauses, trails as lines fading into the background, the strip's readouts. Editing a frame or adding a phase keeps the frame shown as a structure of its own and closes the trajectory.
    - Status bar: the tool hint is shortened to the room the readouts leave (a long message overlapped the GPU readout).
  - **Command line:** `--frame N` (from 1; waits until the index finds it), `--play`, `--fps`, `--repeat loop|once|bounce`, `--between 0–9`, `--dt FS`, `--unwrap`, `--keep-bonds`, `--trail N`, `--lammps-types 1=Ti,2=O`. With `--offscreen`, a trajectory is indexed and its frame drawn; with `--play` the frames are prepared one after another and the rate printed.
  - **Tried by hand in the window** (computer use): play and pause (button and Space), stepping with →, fps, LOOP · ONCE · BOUNCE, the options popup (unwrap, Δt, trails), the selection kept while playing, trails of a diffusing atom, the LAMMPS types dialog (at start and after the open dialog), saving a project and opening it again (from the command line and the open dialog, frame and settings restored), two tabs with their own playback, and 1M atoms with *Keep bonds*. Found and fixed while trying: frames came at half the rate set; the strip's controls moved as the time text changed width; trails stayed off for atoms selected before trails were turned on; a project opened at start did not open its trajectory; the status bar stayed on "Playing" after a pause.
  - **Measurements** (reference machine, release; SrTiO₃ 59³ supercell, 1,026,895 atoms, XDATCAR of 24 frames, 912 MB):

    | Step | Time |
    |---|---|
    | Writing (`XdatcarWriter`) | 5.3 s |
    | Opening (header and first frame) | 178 ms |
    | Finding the frames (index) | 418 ms (2.2 GB/s) |
    | Decoding a frame | median 27.8 ms |
    | Decoding a frame and making its structure | 33.8 ms |
    | Preparing a frame, bonds found every frame | 282 ms (3.6 frames/s) |
    | Preparing a frame, *Keep bonds* | 47 ms (14.2 frames/s) |
    | In the window, *Keep bonds*, 30 fps asked | 16.4 frames/s shown |
    | In the window, *Keep bonds*, 10 fps asked | 10.0 frames/s shown |

    A 320-atom run of 200 frames prepares a frame in 0.4 ms with bonds found every frame.
- **Phase 7b decisions (2026-12-12, one round of questions):**
  - *The user's decisions (all the recommended option):*
    - Formats: a PNG sequence, GIF (`gif`, MIT) and AV1 in MP4 (`rav1e`, BSD-2, pure Rust without its `asm` feature, so no nasm is needed; the MP4 writer is our own) built in; H.264 MP4 when ffmpeg is on the system. Two new packages: `gif` and `rav1e`.
    - One timeline: the trajectory's frames (a range, every n-th) and the camera keys on the same timeline; without a trajectory, a camera animation alone with a length in frames. The video's length comes from its frames and fps.
    - Camera keys on the playback strip: a ◆ button keeps the view at the frame shown; keys show as diamonds on the slider (a click goes there, a drag moves the key, a right click deletes it); the views between keys are filled in smoothly. A ready-made turntable (degrees around the vertical, over the whole timeline). Without a trajectory the strip shows when a camera animation is started.
    - *Save Trajectory As…*: XDATCAR, extXYZ or LAMMPS dump; a range and every n-th frame; positions as shown (unwrapped if *Unwrap* is on).
  - *My decisions (to be detailed while building):*
    - Every video frame is rendered like an exported image (accumulated to full quality, the same lighting and sizes that grow with the image), then encoded on another thread; a few frames wait between them, so memory stays bounded. The 3D view keeps its last frame meanwhile; a window shows the progress and can cancel.
    - AV1: 8-bit 4:2:0, BT.709, even sizes; a quality setting maps to the quantizer; rav1e's speed preset is chosen by measurement. MP4: written as frames come (`mdat` first, `moov` at the end; 64-bit offsets past 4 GiB). GIF: a palette per frame (NeuQuant), delays in hundredths of a second, at most 50 fps, looping. PNG sequence: `name_00001.png`, …. H.264: frames piped to `ffmpeg` (libx264, CRF from the quality, yuv420p).
    - Camera keys hold the target, the turn (yaw, pitch), the distance and the field of view; between keys they follow a cubic curve through the keys (Catmull–Rom, the distance on a log scale, the yaw the short way round), easing in and out at the first and last key. A turntable adds its angle on top, so a loop closes. *Camera follows the keys* (on by default) can be turned off to look around while playing.
    - With a trajectory, the video's frames are its frames (with the steps between frames when every frame is taken); an optional time label in a corner (time and step).
    - Projects keep the camera keys, the turntable and a camera animation's length and speed.
    - Command line: `--video out.mp4` (or `.gif`, a `.png` pattern; `--video-codec h264`), `--video-size`, `--video-fps`, `--video-quality`, `--frames first:last:every`, `--turntable 360`, `--video-length`, `--time-label`, `--save-trajectory out.xdatcar`; in the window and with `--offscreen` *(as built: `--video` only with `--offscreen`, see "Phase 7b results")* (without a window: the trajectory and a turntable, no keys).
- **Phase 7b results (2026-12-12):**
  - **Video** (`video`): `VideoWriter` encodes on a thread of its own behind a queue of three frames; the window offers a frame and keeps it while the queue is full, the command line waits. AV1 with rav1e: speed preset 10, one tile per thread, the quantizer from the quality, BT.709 limited range 4:2:0, a key frame at least every 10 s. Our MP4 writer: `ftyp`, `mdat` as frames come, `moov` at the end with `av1C` from rav1e's sequence header, `co64` past 4 GiB. GIF: a palette per frame, delays of 3 and 4 hundredths in turn at 30 fps so the length comes out right, at most 50 fps, looping. PNG sequence: `name_00001.png`, …. H.264: frames piped to `ffmpeg` (libx264, CRF from the quality, yuv420p) when it is on the path; the choice is greyed out otherwise. MP4 sizes are made even; sides up to 8,192 pixels.
  - **Camera keys** (`animation`): a key holds the target, yaw, pitch, distance and field of view at a place on the timeline. Between keys: a cubic Hermite curve with Catmull–Rom tangents (none at the first and last key, so the camera eases there), the distance on a log scale, the yaw the short way round. The turntable adds degrees × place ÷ length on top; a key kept while it is on has its turn taken off, so the view comes back as it was kept. Without keys the turntable turns the current view. Each tab keeps its keys and its camera animation (swapped with the tab's view); the camera follows only when the place on the timeline changes, so the view can be turned by hand while paused.
  - **Strip and windows:** ◆ KEY (and `K`) keeps the view at the place shown; keys are diamonds on the slider (a click goes there, a drag moves the key, a right click deletes it); VIDEO… opens *Export Video*. The options popup gains a Camera section (*Camera follows the keys*, turntable and degrees, the key count, Clear) and, without a trajectory, the length in frames. **View → Camera Animation** starts a camera animation without a trajectory (120 frames at 30 fps by default; 2 to 100,000 frames), with LOOP · ONCE · BOUNCE; its close cross keeps the keys. *Export Video*: size (720p, 1080p, 1440p, 4K, the view's size, or typed), frames (first, last, every n-th; with every frame, the steps between frames too), format, fps, quality, a corner label (frame, time, step), selection marks, and a summary. Each video frame is rendered like an exported image (32 accumulated samples, lines and labels growing with the image) in time slices, so the window keeps responding; playback pauses, hover and selection marks are hidden unless asked, and the frame and the view come back afterwards. A progress window shows the frame, the time so far and the time left; Stop keeps a valid video of the frames made. *Save Trajectory As…*: XDATCAR (with a cell per frame when the cell changes), extended XYZ (the step in each frame's comment) or LAMMPS dump (`DumpWriter`: orthogonal or triclinic boxes, an `element` column, `xu yu zu` when unwrapped), on a thread with a progress bar.
  - **Command line:** `--video` with `--offscreen` (.mp4, .gif, or .png for numbered frames), `--video-codec av1|h264`, `--video-size`, `--video-fps`, `--video-quality`, `--video-length`, `--frames F:L:N`, `--turntable DEG`, `--time-label`; `--save-trajectory` writes the file and exits without a window. The offscreen video prints its frames, size, format, file size and the time a frame (and how much of it was rendering).
  - **Changed while building:** `--video` only runs with `--offscreen` (as `--image` does); in the window videos come from *Export Video*. rav1e's fastest preset (10) was chosen by measurement (below). H.265 and WebM were not added.
  - **Tried by hand in the window** (computer use): keeping keys with ◆ KEY and `K`, moving one by dragging, deleting one by a right click, the views between keys, the turntable with and without keys, the Camera options, *Export Video* from the strip and the File menu (AV1 720p with the corner label: 50 frames, 2.1 MB, 11 s; a GIF of a camera animation, 480×300, 120 frames, checked frame by frame), Stop (25 frames kept, a valid MP4), *Save Trajectory As* (LAMMPS dump, frames 1–20, unwrapped), a camera animation without a trajectory (started from the View menu, played, closed and started again with its keys), and switching tabs. Found and fixed while trying: a long status message ran over the readouts (now shortened to the room they leave, like the tool hint); after switching tabs the first seek did not turn the camera with the turntable (the tab's place on the timeline is now kept); the camera animation's close button was a text cross (now the panels' close button).
  - **Measurements** (reference machine, release; `--offscreen` with `--video`):

    | Video | Frames | A frame | File |
    |---|---|---|---|
    | 320 atoms (XDATCAR), 1280x720 AV1, `--frames ::2 --turntable 360 --time-label` | 100 | 202 ms | 4.2 MB |
    | 320 atoms (LAMMPS dump), 480x270 GIF at 20 fps | 50 | 14 ms | 1.4 MB |
    | 1,026,895 atoms, 1920x1080 AV1, *Keep bonds* | 24 | 779 ms (284 ms rendering) | 3.3 MB |
    | 1,026,895 atoms, 1920x1080 AV1, bonds every frame | 24 | 897 ms (297 ms rendering) | — |

    rav1e on the 320-atom run: one tile per thread brought a 720p frame from 1.6 s to 0.53 s at speed preset 8; preset 10 takes 0.20 s at 720p and 0.44 s at 1080p, for files about 40 % larger than preset 8; low-latency mode (no frame reordering) took 0.14 s but made larger files, so it is not used. All 100 frames of the 720p video decode in a browser; at 1.6 s the label reads frame 97 and the view has turned about 173°.
- **Phase 7c decisions (2026-12-12, one round of questions):**
  - *The user's decisions (all the recommended option):*
    - phonopy's `band.yaml`, `mesh.yaml` and `qpoints.yaml` are read by our own small reader for phonopy's layout: no YAML package. A large `mesh.yaml` is indexed by q-point in one pass, and a q-point's eigenvectors are decoded when they are needed.
    - A mode with q ≠ 0 is shown in the smallest diagonal supercell commensurate with q, chosen automatically; the user can make it larger. A q with no small denominator takes the nearest one, with a warning.
    - A MODES tab in the bottom panel: q-points and their bands with frequencies (THz, cm⁻¹ or meV; imaginary modes negative and marked); choosing a band shows its mode. Amplitude, phase, frames per period, the supercell and the arrows sit in the tab's top bar *(as built: in a settings column at the tab's left; the top bar holds the unit and a summary)*. The mode plays on the 7a/7b strip, so *Export Video* records it.
    - Validation against phonopy itself: phonopy is installed with pip in a virtual environment under `target\` (git-ignored; for development only, about 313 MB with SciPy and Matplotlib). `tools/phonopy_reference.py` builds small crystals with spring-model force constants (rock salt, wurtzite, and an unstable CsCl with imaginary modes), has phonopy write the three yaml files and the modulations of chosen modes (`crates/io/tests/phonopy/`), and the tests compare against them. Nothing is added to the program.
  - *My decisions (to be detailed while building):*
    - The structure is the primitive cell of the yaml (`lattice`, `points`: symbol, fractional coordinates, mass), with phonopy's masses. `qpoints.yaml` carries no structure (found while preparing the references): it is taken from `phonopy.yaml`, `phonopy_disp.yaml`, `band.yaml` or `mesh.yaml` in the same folder, whichever has the same atom count and reciprocal lattice; without one, an error says what to put next to it.
    - A phonopy yaml opens like a structure file (open dialog, command line, dropping it on the window; compressed too), in a tab of its own with the primitive cell, and brings up the MODES tab.
    - Without eigenvectors (phonopy writes them only when asked: `--eigvecs`, `EIGENVECTORS = .TRUE.`), the tab lists the frequencies and says how to get the eigenvectors; animation and arrows are off.
    - Displacements follow phonopy's modulation: u_j = A / √(N m_j) · e^{iφ} · e_j · e^{2πi q·r_j}, with r_j the atom's position in the primitive cell's fractional coordinates and the phase fixed on the first largest component, as phonopy does; q is snapped to the rational value of the supercell. The amplitude set in the window is the largest displacement of any atom in Å; phonopy's own amplitude (√amu·Å) is used by the tests.
    - The mode plays as a periodic trajectory computed when a frame is asked for (no frames stored): frame k of N shows Re[u · e^{−2πik/N}]; LOOP and *Keep bonds* by default (the bonds of the undisplaced cell); the strip shows the phase. Degenerate bands are shown one at a time, as phonopy's eigensolver gives them.
    - Arrows: the vectors feature draws the displacement pattern (Re u at the phase set) as a per-atom column, scaled automatically; they move with the atoms.
    - Projects keep the yaml's path, the mode shown and its settings; the yaml is not copied (as with trajectories).
    - Command line: `--mode Q:BAND` (both from 1), `--mode-amplitude Å`, `--mode-supercell AxBxC`, `--mode-frames N`, `--mode-phase DEG`; with `--offscreen` and `--video`, a video of the mode.
    - The mode model stays general enough for Phase 8's Γ-point modes of crystals and molecules (OUTCAR, Gaussian, ORCA).
    - *Done when:* the frequencies and eigenvectors read are those phonopy wrote; the supercell displacements match phonopy's modulations within 10⁻⁶ Å at Γ and at q ≠ 0 (fcc X, L and general points, the hexagonal K point, degenerate and imaginary modes); opening a large `mesh.yaml` is measured.
- **Phase 7c results (2026-12-12):**
  - **Reading** (`yaml`, `phonopy`): the YAML reader takes block mappings and sequences by indentation, flow sequences, plain and quoted scalars and comments (no anchors, tags or multi-line scalars), and reads only headers. The `phonon:` list is split at its q-points; frequencies are read for all of them at once, side by side; a q-point's eigenvectors are read when its mode is asked for, by a positional read of the plain file, or from memory for a compressed one. A file is recognized by its name (`band*.yaml`, `mesh*.yaml`, `qpoints*.yaml`, compressed too) or, for another `.yaml`, by its first 8 KB (`nqpoint:` with `phonon:` or `reciprocal_lattice:`; `mesh:` or the band path's keys tell the kind). Lengths in Bohr (the header's `length_unit`) become Å. A `qpoints.yaml` takes its structure from a sibling file with the same atom count and reciprocal lattice (within 10⁻⁶, relative); without one, the error names the files to put next to it.
  - **Modes** (`core::modes`): `commensurate` snaps each component of q to m/n with |q − m/n| < 2·10⁻⁶ for the smallest n ≤ 100, else takes the n ≤ 100 with the smallest error and says that q was rounded. `modulation` gives phonopy's complex displacements per supercell atom (atoms ordered as phonopy's supercell: primitive atom, then cells along a fastest), scaled so the largest |Re(u e^{−iθ})| over the period, the semi-major axis of each atom's ellipse, is the amplitude in Å. Frame k of N is the rest cell plus Re(u e^{−2πik/N}).
  - **In the app** (`modes`, `ui::modes`, `app::modes`): the mode is a `Trajectory` of format `Mode` with `Data::Computed`, a `FrameSource` that makes a frame when the worker asks (no file, nothing stored), so playback, *Keep bonds*, camera keys, *Export Video* and *Save Trajectory As* work unchanged. A mode made again (another amplitude, phase, frame count or supercell) keeps the playback settings, the place in the period and whether it played, and keeps the camera while the supercell stays the same. The arrows use the `mode_displacement` column (the pattern at the phase set), 2.5 Å for the longest by default; when the mode is made again in the same cells they keep their style and the longest keeps its drawn length. REST CELL (and closing the mode) shows the primitive cell again. The strip reads "phase N°" in place of time and step.
  - **Projects** (version 6): `modes` holds the file's path (absolute), the q-point picked, the mode shown (q and band), the settings, the frame and the playback settings. On opening, the file is read again and the mode made again at that frame; a file that is gone or a mode that no longer fits leaves the cell as saved, with a note. A trajectory path given relative on the command line is now saved absolute too, so projects open from any folder.
  - **Command line:** `--mode Q:BAND` (from 1) with `--mode-amplitude`, `--mode-phase`, `--mode-frames`, `--mode-supercell AxBxC`; `--mode` sets *Keep bonds* and 30 fps unless `--fps` is given; a `--mode-…` option without `--mode`, a range out of bounds, or `--save-trajectory` of a modes file without `--mode` is an error. With `--offscreen`, images, videos (arrows drawn in every frame) and `--save-trajectory` of a mode; it prints the mode and its cells.
  - **Changed while building:** the settings sit in a column at the tab's left instead of the top bar (the top bar was too narrow for six fields). The largest denominator of q was first 24; a 40×40×40 mesh's q = (−1/40, −1/40, −1/40) was then rounded to Γ in one cell, so it became 100, and an inexact q takes the nearest fraction. Arrows were first 1.5 Å long, hidden inside the spheres of a small cell; a mode's are 2.5 Å.
  - **Tried by hand in the window** (computer use): opening a `band.yaml` (the MODES tab comes to the front), picking X and band 3 (2×1×2 cells, 8 atoms, playing with arrows), typing a largest displacement of 1.2 and 2 Å while it plays, ×a = 2 (4×1×2, 16 atoms, still playing), arrows off and on, cm⁻¹, REST CELL, opening the CsCl `band.yaml` in a second tab from *File → Open* (the hint for a file without eigenvectors; `1.503i ×2` at M), switching tabs (each keeps its modes), and a project saved with `--mode 2:3 --save-project` and opened from another folder (the mode came back playing). Found and fixed while trying: arrows grew with the amplitude (they now keep their length), and a project saved the relative path given on the command line.
  - **Measurements** (reference machine, release): phonopy wrote a 40×40×40 mesh of the NaCl model without symmetry, with eigenvectors (64,000 q-points, 158.5 MB) in 3.2 s. MERGEN3D opens it, scene included, in 0.19 s. `--mode 64000:4` (q = (−1/40, −1/40, −1/40), 7.248 THz) takes 40×40×40 cells of 128,000 atoms: shown in 0.25 s (132,921 spheres, 384,000 bonds, 14.7 MB on the GPU); 30 frames are prepared at 185 frames/s (4.2 ms median, *Keep bonds*). NaCl at X, band 3 (3.980 THz, 2×1×2): an 800×600 AV1 video of 30 frames in 2.6 s (85 ms a frame, 23 ms of it rendering, 0.1 MB); `--save-trajectory` wrote the period as extended XYZ with the `mode_displacement` column.
  - **Validation:** phonopy 4.14.0 in a venv under `target\` (not in the repository). `tools/phonopy_reference.py` writes the yaml files of three spring models (rock salt; wurtzite, with degenerate bands and a compressed `band.yaml.xz`; an unstable CsCl with imaginary modes, its band structure without eigenvectors and its `qpoints.yaml` beside a `phonopy.yaml`) and 13 modulated supercells; the tests read the files and compare: 7·10⁻¹⁰ Å at most (the files' 10 decimals).
- **Phase 7d decisions (2026-12-12, one round of questions; asked for by the user after Phase 9, "it does not support .traj files"):**
  - *The user's decisions (the recommended option, except the test files):*
    - ASE's `.traj` (ULM, the binary format of `ase.io.Trajectory`) is read and written: it opens and plays like the other trajectories, and *Save Trajectory As* and `--save-trajectory run.traj` write it so that ASE reads it back.
    - Per frame, the positions, the cell and the energy are read; the energy of the frame shown is in the strip, and extXYZ's `energy=` goes to the same place. Forces, momenta, stress and magnetic moments are left out, as for the other trajectories.
    - Test files: the user's own. `docs/ScSI300K.traj` (in the working folder, not in the repository: 120 atoms of Sc, S and I, 701 frames of a 300 K Langevin run written by ASE 3.29, with energies, forces, momenta and stress) is checked against what ASE reads.
    - A small step, 7d, with its own approval; the v0.3 release step comes after it.
  - *My decisions (to be detailed while building):*
    - The reader (`mergen3d-io`, `ase`): the header (`- of Ulm`, or the older `AFFormat`; the tag `ASE-Trajectory`; the version; the item count; the offsets table) gives every frame's place at once. The first frame shows on opening; the background pass reads each frame's JSON only, to check that frames repeating the header (ASE writes it again when pbc, masses or constraints change) have the same atoms: a frame with other atoms ends the trajectory before it, as in the other formats. A frame reads its JSON, then its positions by a positional read.
    - A small JSON reader of our own: ASE's JSON may hold `NaN` and `Infinity`, which serde_json refuses. Arrays: float64 or float32 positions, int64 or int32 numbers, little- or big-endian (`_little_endian`).
    - A zero cell (molecules) is no cell; pbc from the file. ASE's `FixAtoms` constraint becomes selective dynamics (F F F), shown as for a POSCAR; tags, masses, momenta, initial moments and charges are not read.
    - Time: for runs ASE's molecular dynamics wrote (`description` with `timestep` and `interval`), frame k is step k·interval and the time step in fs is filled in as Δt when Δt is 0, so the strip shows the time without typing. Optimizations count frames.
    - The energy (the calculator's `energy`, eV) is shown after the time and step (`E -705.926 eV`), and in the video's corner with *Time label*.
    - Writing: a header item (version 1, pbc, numbers, and atoms fixed on all three axes as `FixAtoms`), then per frame the positions (unwrapped if asked), the cell and the energy when known; the offsets table sized to a power of 42, as ASE sizes it, so that ASE can append to the file.
    - A `.traj` with one frame opens as a structure; `.traj.gz` and the other compressions as for other files; old pickle trajectories are refused with a note to convert them with ASE.
    - Done when: every frame of the user's file reads as ASE reads it (positions, cells, energies); ASE reads back the files written (positions, cell, energy, constraints); made-up files cover the variants (float32 and int32, big-endian, repeated headers, a zero cell, `FixAtoms`, `AFFormat`); tests, README, CHANGELOG.
- **Phase 7d results (2026-12-13):**
  - **Reading** (`mergen3d-io`, `ase`): the header's tag must be `ASE-Trajectory` (a GPAW file, also ULM, is refused by its tag; a pickle trajectory by its magic, with how to convert it). The offsets table gives the frames; the first frame is read on opening, and `Trajectory::index` reads each later frame's JSON only (0.3 ms for 24 frames), checking repeated headers and the shape of the positions; a frame that fails ends the trajectory before it, with a note. A frame reads its JSON (the span kept by the index), then its positions by one positional read, decoded in parallel. Arrays: float64, float32, int64, int32, int16, int8, uint8, bool, in either byte order; a cell as a list, a stored array, ASE's `__ndarray__`, or three lengths. The energy is the `calculator.` child's `energy`. `FixAtoms` and `FixCartesian` (indices or a mask of every atom) become the selective-dynamics column; other constraints are named in a warning.
  - **JSON:** a reader of our own (about 200 lines): `NaN`, `Infinity`, `-Infinity`, escapes with surrogate pairs, nesting at most 128 deep.
  - **Time:** for `description.type == "molecular-dynamics"` with a timestep, frame k is step k·interval and `Trajectory::time_step_fs` is the timestep over ASE's fs (0.09822694788464063); `PlaybackSettings::dt_for` takes it when Δt is 0, in `Playback::start` (the window) and in videos made without a window.
  - **Energy:** `Frame::energy` (ASE; extXYZ `energy=` through the frame's comment line); the worker's `Stamp` carries the step and energy of a frame to the strip (`E -705.926 eV` after the time and step, in a slot of its own 112 px wide, there only when the file gives energies) and to the video's corner label.
  - **Writing** (`ase::TrajWriter`): the header, then per frame the arrays (8-byte aligned, `#` padding) and the item as ASE writes them; the first item holds `version`, `pbc`, `numbers` (int64) and `constraints`; every item the positions (float64), the cell (zeros for none) and, when known, `calculator.` with `name` and `energy`. `finish` puts the offsets table at the end with room for the next power of 42 (one frame: the header's own slot), as ASE's appending expects. Numbers are written as Rust's shortest round-trip form, which Python reads back to the same bits.
  - **In the app:** `TrajectoryOut::Ase` in *Save Trajectory As* and `--save-trajectory x.traj`; *File → Open* and dropping take `.traj` through the trajectory formats; a one-frame `.traj` opens as a structure (`Scene::from_trajectory`, so a project keeps it as a record, since `.traj` is not a structure format).
  - **Changed while building:** nothing of the decisions. The energy first shared the time's slot and was cut off (seen in the window test); it has its own slot now. Found while building: saving a trajectory as extended XYZ copied the first frame's `energy=` (kept in the first structure's info) to every frame; each frame now writes its own. The indexing rate in `--benchmark --play` is left out for `.traj`, where no bytes are scanned.
  - **Validation:** the user's `docs/ScSI300K.traj` (120 atoms, 701 frames, Langevin at 300 K, ASE 3.29; not in the repository): `tools/ase_traj.py reference` writes ASE's reading, and the ignored test `ase_reads_as_ase_does` finds every frame's positions, cell and energy equal bit for bit (opened and indexed in 7.9 ms, all frames read in 34 ms, time step 1.0 fs). Written again with `--save-trajectory` (all frames, and every 10th), ASE reads the same atoms, pbc, positions, cells and energies (`tools/ase_traj.py compare`) and appends a frame to a copy (`append`). A NEB folder of POSCARs with selective dynamics saved as `.traj` gives ASE `FixAtoms [0, 1]` and `FixCartesian [2]` along z; three frames saved as extended XYZ give ASE their own energies. ASE 3.30 was used, installed on the machine (not in the repository).
  - **Tried in the window** (computer use, background screenshots only): the user's file opened with `--frame 300` shows `300 / 701`, `2990.0 fs · step 2990` (Δt filled in as 1 fs) and `E -701.127 eV`, ASE's −701.1266 eV for that frame; the tab reads TRAJ. The *Save Trajectory* window's new format was not clicked through (it lists `TrajectoryOut::ALL`; saving was checked from the command line and in tests).
  - **Measurements** (reference machine, release; `large_trajectory.rs`, ignored test `million_atom_ase_trajectory`, and `--offscreen 800x600 --benchmark 12 --play`): 1,026,895 atoms, 24 frames, 600 MB written in 0.8 s; opened in 56 ms; frames found in 0.3 ms; a frame decoded in 13.5 ms (28 ms from the same frames as an XDATCAR); with bonds found every frame 291 ms a frame (3.4 frames/s), with *Keep bonds* 31.9 ms (19.0 frames/s).
  - **Tests:** 608 tests. `ase_trajectory.rs`: written files read back bit for bit with ASE's layout (the count, the table's room of 42² after 50 frames, one frame in the header's slot); made-up files with `AFFormat`, int32 numbers, float32 positions, a zero cell, `FixAtoms` and an unknown constraint, NaN in the info, an MD description (2 fs, every 5th step), a big-endian frame, a cell as `__ndarray__` and as lengths, a repeated header with the same atoms and one with other atoms, gzip; GPAW, pickle, empty and text files refused; a frame past the end; names and sniffing; extXYZ energies. In `ase`: JSON, numbers and strings for Python, constraints both ways. In the app: opening and saving `.traj` (one frame as a structure), energies reaching the strip and saved files, the file's time step.

- **Phase 7e decisions (2027-01-01, one round of questions; picked by the user from a list of possible calculations, as an exception to keeping the analysis side small):**
  - *The user's decisions (all the recommended option):*
    - The ANALYSIS tab gets an **MD** view. Curves against time stand one above the other on one time axis, and the left side picks which are shown; the mean squared displacement and the averaged radial distribution are pages of their own. A vertical line marks the frame shown, and a click goes to a frame.
    - Distances and angles: every measurement made in the 3D view becomes a curve, and every kind of bond gets its mean length with the band from its shortest to its longest.
    - Equilibration: all frames count at first; the range is narrowed with the From and To boxes or by dragging its limits in the plot. Averages, the displacements and the distribution come from the range only, and what is outside is drawn faint.
    - Energies and velocities come from the trajectory file itself (ASE `.traj`, extXYZ, LAMMPS dumps). An XDATCAR holds neither, so it gives distances, displacements and the distribution; `OSZICAR` is not read.
  - *My decisions (to be detailed while building):*
    - Velocities are read on request only (`Trajectory::frame_and_motion`), so playing a run costs what it did. ASE's momenta (also extXYZ `momenta`) have a known unit and may come with masses of their own; velocities of LAMMPS dumps and extXYZ `vel` do not say theirs unless the dump has `ITEM: UNITS`, so the view shows the unit taken and lets it be changed.
    - The temperature is 2 E_kin / (N_f k_B) with the degrees of freedom the writing program counts: 3N less the fixed ones for ASE, 3N − 3 for LAMMPS.
    - The bonds followed are those of the first frame, over unwrapped positions: a bond that breaks shows as a longest length that runs away rather than vanishing from the mean.
    - Displacements per element and of all atoms, either averaged over start times (lags up to half the range) or from the range's first frame; in space, in the a–b plane or along its normal; the drift of the center of mass can be taken out. The diffusion coefficient is the slope over 2d within a fit range, shown with the exponent of MSD ∝ t^α, and the view says so when the atoms only vibrate in place.
    - The averaged distribution is the mean of the RDF view's g(r) over the frames of the range, evenly picked when there are many.
    - Everything runs in the background, in one pass over the file, and can be stopped; tables as CSV, plots as SVG, PDF and PNG; the same from the command line.
    - Left out: vibrational spectra from the velocities (offered as a later step), pressure and stress, clusters, CNA, Voronoi.
    - Done when: a real run of the user's gives the energies, temperatures, displacements and distribution an independent script computes; tests, README, CHANGELOG.
- **Phase 7e results (2027-01-01; approved):**
  - **Reading** (`io`): `Trajectory::frame_and_motion` gives a frame with its velocities, their unit when the file says it, and masses: ASE momenta and masses, extXYZ `momenta`/`vel`/`velo`/`velocities`, LAMMPS `vx vy vz` with `mass` and `ITEM: UNITS`. Playing a run does not read them.
  - **Calculations** (`analysis::dynamics`): kinetic sum and temperature, unwrapping (the file's images or frame by frame), bond lengths per kind, the atoms' paths (`Track`), mean squared displacement over every start or the first (by element, in space, a–b or its normal, with the center of mass held), the fitted line with D and the exponent, and the mean of `rdf` over frames.
  - **The view** (`analysis/md.rs`, `ui/md.rs`): TIME, MSD and RDF pages as decided. One background pass reads the file; displacements and distributions run as their own jobs on what it kept and stop when their settings change. Paths take 512 MB and 4,000 frames at most, every n-th frame beyond that, and the view says so; the mean distribution takes 1,000 frames at most. The range and the measurements are kept per tab, not in projects. Energies and temperatures always use every frame.
  - **Plots** (`plot`): stacked plots on one x axis and bands between two curves, on screen and in SVG, PDF and PNG.
  - **Found on the way:** the search for frames counted the line ends of the whole 4 MB buffer again for every frame (since 7a, also in v0.3.0). 100,000 extXYZ frames of 8 atoms: 65 s before, 0.1 s now.
  - **Checked** against a numpy script of its own on a 701-frame Langevin run (120 atoms, ASE): kinetic and potential energy, temperature, mean, shortest and longest bond lengths and displacements agree to the digits written (5·10⁻⁷); running coordination numbers to one pair at a bin's edge (8·10⁻⁵). All three pages were looked at in the real window (`--window-shot`).
  - **Mouse:** dragging the limits, clicking to a frame, zooming about the pointer and panning are tested with pointer events sent to egui, not yet tried by hand in the window.
  - **Measurements** (release): the 701-frame run read in 47 ms; 100,000 frames of 8 atoms read in 1.9 s and drawn with four plots at 204 frames/s (the 701-frame run at 676).
  - **Known limits:** element masses come from the program's rounded table when the file gives none (ASE's default masses differ in the fifth digit); a measurement follows atoms, not the nearest images; no error bars on D.
  - **Faces of the cell** (asked for by the user after trying the phase, 2027-01-01): atoms that vibrate about a face were drawn on one side, the other or both from frame to frame (122–149 spheres for the 120 atoms of their run). Now an atom within 2 Å and a quarter of the cell of where the first frame has it is drawn with the copies it has there (`display::build_from_sites`, `Recipe::hold`), so the run draws 149 spheres and 268 bonds in all 701 frames. What a frame shows still does not depend on the frames shown before it. Beyond that distance the old rule holds, so a crystal that drifts as a whole by more than 2 Å shows the effect again (*Unwrap* avoids it). 3 ms more per frame for 195,112 atoms (35 → 38 ms).
  - **Tests:** 639 (29 more than the release step); clippy (`-D warnings`) and rustfmt clean.

### Phase 8 — DFT and quantum-chemistry outputs, lean *(Phase 7 until 2026-12-09)* (set aside from 2026-12-12 to 2027-01-01)
- vasprun.xml, OUTCAR, QE, CASTEP, FHI-aims; Gaussian and ORCA: structure, energy, forces, moments, frequencies; the last structure and a list of steps
- A corpus of real files (including the open item from Phase 4)
- **Done when:** every format has tests with real files. (The MO grids of the old done criterion moved to the optional list.)
- **Phase 8 decisions (2027-01-01, one round of questions):**
  - *The user's decisions:*
    - **Split:** none — all six programs (VASP, Quantum ESPRESSO, CASTEP, FHI-aims, Gaussian, ORCA) in one phase.
    - **Real files:** 60 files (17 MB) of the test sets of pymatgen, aiida-quantumespresso, NOMAD's electronic-parsers and cclib were downloaded with permission, at fixed commits (`tools/fetch_dft_files.py`). They stay on the developer's computer (`tests/corpus/dft`, ignored by git) and never go into the repository: tests on them are skipped where the folder is missing, and the tests of the repository use short samples written for it.
    - **Validation:** against ASE (VASP, Quantum ESPRESSO, CASTEP, FHI-aims) and cclib (Gaussian, ORCA).
    - **Steps:** a CALCULATION tab in the bottom panel: program, functional, cutoff, k-points, convergence; each step's energy, ΔE, largest force, pressure and moment in a table, energy and largest force against the step in a plot. A click on a row or the plot goes to that step; files open at the last structure; the steps play on the timeline.
  - *My technical decisions (open to objection):*
    - One model for every program (`io::calculation`): what was calculated (as labelled values), how it ended, its steps (structure, energies, forces, stress, moments) and its vibrational modes.
    - Energies are in eV. The energy shown is the one extrapolated to zero smearing where the program gives it (VASP, CASTEP, FHI-aims), as ASE takes it; the free energy is in the tooltip. For Gaussian and ORCA, hartree is shown too.
    - A file with one step opens as a structure, one with several as frames of the timeline, so unwrapping, trails, MD analysis, video and *Save Trajectory As* work on them as they are. Both have the CALCULATION tab.
    - Forces and moments are per-atom columns of the step shown: the Vectors window draws them, off until asked for.
    - Modes (OUTCAR, vasprun.xml, Gaussian, ORCA) go to the MODES tab of Phase 7c as Γ-point modes of the last structure; molecules are allowed there now.
    - Files are recognized by their contents, whatever their name (`.out` and `.log` say nothing).
    - A file cut short (a run that stopped or still goes on) opens with the steps it has, and the tab says so.
    - Input files are read as structures and can be written: QE, `.cell`, `geometry.in`, `.gjf`, `.inp`. When the tab came from a file of the same program, everything else in it (cutoff, k-points, method) is kept and only the structure is replaced; otherwise a short template with marked placeholders is written.
    - Left out: orbitals and densities, IR and Raman spectra, the molecule builder, Molden, `.fchk`, mmCIF, SHELX, `.vesta` (as decided on 2026-12-12); band structures and densities of states.
- **Phase 8 results (2027-01-01; approved):**
  - **Readers** (`io::calculation`): one reader per file kind gives a `Calculation` (settings as labelled values, ending, steps, modes). Nothing is matched by file name. A file cut anywhere gives the steps before the cut (tested by cutting every sample at many places).
  - **Inputs** (`io::input`): each is read into a structure and written by replacing only the spans of its text that hold the cell and the atoms, so comments, order and every other setting stay. Z-matrices (Gaussian, ORCA) are read; written structures are Cartesian.
  - **In the window:** the CALCULATION tab (`ui::calculation`), the steps as a trajectory without reading the file again, modes through Phase 7c's panel, as Γ modes, without a supercell for molecules. Projects (version 7) keep the path, the step and the mode.
  - **Command line:** `--steps`, `--steps-plot`; `--frame`, `--mode`, `--md…`, `--video` and `--save-trajectory` take output files.
  - **Validation:** 51 outputs. ASE 3.30.0 and cclib 1.8.1 read 48 of them, and everything they read (energies, forces, stresses, moments, cells, positions, frequencies, vectors) agrees in 46. In the other two ASE is at fault: it reads one step of 23 of `TiO2-geom.castep`, and wrong last positions of `HO_md-H2O_periodic_MD.out`. Three files ASE cannot read (`OUTCAR.Al`, `fixed_coords_relax.out`, `magnetic_moments_v68.out`). 52 input files and 356 written texts agree with ASE. Whether each electronic cycle converged was checked against the files' own energies and lines.
  - **Real densities** (open since Phase 4): CHGCAR without spin, with spin and non-collinear, LOCPOT and ELFCAR agree with an independent reading to 1.3e-7 (single precision) and integrate to their electrons (1, 1, 44).
  - **Measured:** a synthetic OUTCAR of 95 MB (5,000 steps of 200 atoms) opens in about 0.7 s.
  - **Found while building:** Gaussian writes modes in its standard orientation, the steps in the input's: the vectors are turned between the two. VASP 5.2 lists `NELM` twice in vasprun.xml, and the second value (of its GW part) marked every converged cycle as unconverged: the first counts. A step opened from a file is drawn with the copies at the cell's faces that it has when the steps play.
  - **Tried by hand in the window** (computer use): the step table and the plot by mouse, the readout, showing a mode and going back to the steps, three files in tabs; projects opened again at their step and mode.
  - **Tests:** 709 (35 more than 10a): 12 on hand-written samples of every program, inputs read, written and read again, damaged and cut files, the real files where they are present, steps and modes in the app, projects.

### Phase 9 — Path tracer and advanced stylized rendering
- BVH (SAH, parallel build), compute-shader path tracer, material model, HDRI, depth of field
- Progressive viewport preview + tiled final render, OIDN denoiser *(our own denoiser since 2026-12-12)*
- Illustration and sketch styles; SVG/PDF export of the 3D scene
- **Done when:** paper- and cover-quality images; render time targets are set when the phase starts.
- **Phase 9 decisions (2026-12-12, two rounds of questions):**
  - *The user's decisions (all the recommended option):*
    - Two parts with interim approvals: **9a** the path tracer (BVH, materials, lighting, depth of field, denoising, a progressive preview in the 3D view, a Render window, the command line); **9b** illustration and sketch styles and SVG/PDF export of the 3D scene.
    - Denoising by a filter of our own on the GPU: an edge-avoiding à-trous wavelet filter guided by albedo, normal and depth, in WGSL. No OIDN: no new dependency, no download, every adapter.
    - Rays are traced in software: a BVH built on the CPU in parallel (binned SAH, rayon) and traversed in a compute shader. Spheres, ellipsoids, bond cylinders and arrows are intersected analytically, surfaces as triangles. It runs on every adapter, the CI's WARP and lavapipe included, so the GPU tests cover it; hardware ray queries are not used.
    - Lighting: environments generated in the program (a studio with soft area lights, a sky, a plain gradient); nothing is downloaded. The user can load an HDR environment of their own (`.hdr`, `.exr`).
    - The toolbar's RENDER turns the 3D view into a progressive path-traced preview: samples add up while the view is still and start over when it changes; the count shows. A Render window sets the size, samples and denoising, renders large images in tiles and saves them as PNG, TIFF or EXR.
    - Materials by kind of object: atoms, bonds, polyhedra, isosurfaces and the cell each take a preset (matte, glossy, metal, glass) with a roughness; per-element overrides in Properties › Atoms; kept in projects.
    - Time targets (reference machine): the 8,640-atom demo at 1920×1080 with 256 samples and denoising in under 30 s; the preview at 1080p at 8 samples per second or more (the demo); 1M atoms: the BVH built in under 3 s and 2 samples per second or more at 1080p; a 4K cover image of 1,024 samples in under 10 minutes.
  - *My decisions (to be detailed while building):*
    - A new crate, `mergen3d-pathtracer` (§3.1), for the BVH, the primitives and the WGSL kernels; it takes the scene the raster renderer gets (`SceneGeometry`, the settings that size it: atom scale, uniform radius, bond radius) and the isosurfaces' triangles read back from the GPU. No new dependencies.
    - What is path traced: atoms (with pies and ellipsoids), bonds (two halves in their atoms' colors), arrows, polyhedra and lattice planes (translucent faces as thin transparent sheets), isosurfaces, slices (their colors as a matte surface), the unit cell as thin cylinders. Labels, measurements, selection marks and the compass go on top as in the raster view. Volume rendering is not path traced in 9a (a note says so) → if wanted later.
    - The integrator: unidirectional path tracing with the environment sampled by importance (next-event estimation), Russian roulette and a bounce limit; GGX microfacet materials (matte: diffuse; glossy: diffuse under a dielectric coat; metal: a conductor; glass: a rough dielectric with refraction); low-discrepancy samples per pixel; the result goes through the raster view's exposure and AgX tone mapping, so the two views agree in brightness.
    - The background is the scene's background color by default (white pages for papers); the environment can be shown instead, and PNG and EXR can have a transparent background.
    - Depth of field: a thin lens with an aperture and a focus distance; a click on an atom sets the focus. Orthographic views are path traced too (no depth of field).
    - The GPU's work is split into slices of a few milliseconds a frame, so the window keeps responding during a preview and a final render; while the view moves, the preview starts over at once.
    - The Render window: sizes as in *Export Image* (up to 16K), samples, bounces, denoising, environment, depth of field; a progress bar with the time left and Stop, which keeps the image so far.
    - The command line: `--render out.png` with `--offscreen` (as `--image`), `--samples`, `--bounces`, `--environment studio|sky|gradient|file.hdr`, `--no-denoise`, `--focus`, `--aperture`; it prints the BVH and render times.
    - Projects keep the render settings: materials, environment (the path of an HDR file, not the file), samples, bounces, denoising, depth of field.
    - Our own small Radiance `.hdr` reader; `.exr` through the `exr` crate already used for export.
    - Tests: the BVH against brute force on random rays; intersections of every primitive on the CPU; on the GPU, a white furnace test (a white diffuse sphere in a uniform white environment disappears), the silhouette of a sphere against the raster view's, a glass sphere's refraction, the denoiser on a noisy image of a known clean one; README images of the demo.
- **Phase 9a results (2026-12-12):**
  - **The hierarchy** (`bvh`): shapes are referenced as kind and index (sphere, bond, mesh triangle, surface triangle, arrow); a binned SAH (16 bins) splits until 4 shapes, leaves hold up to 8. Nodes of 64 bytes hold both children's boxes, so a ray tests two boxes per node read. Built in parallel with rayon: 42,373 shapes in 16–18 ms, 4,548,303 in 0.96 s. The tree is checked against brute force on random rays.
  - **The scene** (`scene`): taken from what the raster renderer drew, read back from the GPU (`Renderer::read_scene`, the isosurfaces' clipped triangles included), so hidden atoms, boundaries and clipping are the view's; `Renderer::scene_version` counts changes, and the app builds again on a background thread when it moves. Spheres carry their material slot: the five kinds, then elements with their own material.
  - **The kernel** (`pathtrace.wgsl`): exact hits for spheres and ellipsoids (from inside too), bond capsules, arrow cylinders and cones, triangles (Möller–Trumbore). One light sample per bounce: the key light's disk or the environment by its table, weighed against the BSDF by the power heuristic; Russian roulette after the third bounce; indirect light clamped at luminance 16 against fireflies. Materials: matte (Lambert), glossy (Lambert under a GGX coat, f0 0.04), metal (GGX, Schlick with the color as F0), glass (Fresnel dielectric, rough through visible normals; solid for spheres and bonds, a thin sheet for triangles and arrows). Faces with an opacity let camera rays through at random and dim shadow rays by 1 − α. Accumulation keeps 48 bytes a pixel (color and coverage, albedo and luminance², normal and depth).
  - **Light** (`environment`, `hdr`): latitude-longitude maps baked on the CPU and uploaded as half floats with a CDF for sampling; made maps are 512×256. Studio (the raster view's): a bright sky over a dark floor, a fill from the viewer's side and a key light of irradiance 3.3 with a 3° disk, turning with the camera like Gradient; Sky: a sun of irradiance 3.0 over a blue dome, fixed to the scene. HDR images are shrunk to 2048 pixels wide; `.hdr` is read by our own RGBE reader (flat and run-length scanlines, `-Y H +X W`), `.exr` by the `exr` crate.
  - **Denoising and finish** (`resolve.wgsl`): the color is divided by the albedo, smoothed by five à-trous passes (steps 1 to 16, a reach of 62 pixels) weighted by normal, relative depth, coverage and a luminance difference scaled by the local variance, multiplied back, then exposed and tone-mapped by the raster view's AgX.
  - **In the app** (`app::path_trace`, `ui::render`): the raster lighting pass shows the traced image where it has shapes and keeps lines and slices; temporal accumulation, ambient occlusion, shadows and the raster's translucent faces are skipped while tracing. The preview adapts its work per frame (2¹⁵ to 2²⁷ samples a dispatch) to keep frames between 26 and 45 ms and shows the count, the rate and the hierarchy. The Render window renders through *Export Image*'s tiles (1024 pixels, margins of 64 when denoising), each traced to the full count and composited like the view.
  - **Changed while building:** the unit cell and slices keep the raster view's thin lines and colors (they are drawn as flat pixels), so the materials are for atoms, bonds, polyhedra (with lattice planes), isosurfaces and arrows. `--render` is a switch: in the window it turns RENDER on, with `--offscreen` it path traces `--image`. Focus is the camera's target or a distance in Å (no click to focus); orthographic views have no depth of field. The render's progress is *Export Image*'s (percent and Cancel, no time left; Cancel keeps nothing). EXR from a path-traced render is the display-referred image made linear, like *Export Image*'s. The tests compare coverage at known points instead of a silhouette against the raster view, and the white furnace covers glass instead of a refraction picture.
  - **Tried by hand in the window** (computer use): RENDER through *File → Render Image…* and the window's check, orbiting (the picture starts over and fills again), Sky, metal atoms, oxygen as its own glass material in Properties › Atoms, an HDR image opened from the window and shown behind the scene, depth of field with a wider lens, and a 2422×1006 render in three tiles to PNG (no seam: the step across a tile edge is 5.7 levels against 5.2 beside it). Found and fixed: *Render image…* stayed disabled until *Export Image* had been opened (the size now defaults to twice the view's), the window ran off short screens (it now scrolls), the readback of the scene panicked on unaligned bytes, and an image resolved before a reset could show for a frame (a generation count guards it). The RENDER button itself could not be clicked by the tool (a hidden window covers that corner, as before); `--render` and the window's check were used instead.
  - **Measurements** (reference machine, release, Studio, 6 bounces, denoised): the demo (8,640 atoms, 42,373 shapes) at 1920×1080 with 256 samples in 13.8 s (38.4 M samples/s; target 30 s); the preview of the demo in the window at 40.7 samples/s in a 1211×503 view, 12 at 1080p (target 8); 975,560 atoms (4,548,303 shapes): the hierarchy in 0.96 s (target 3 s), 11.1 samples/s at 1080p offscreen (target 2) and 29.8 in the window's view; the demo at 3840×2160 with 1,024 samples in 202 s (target 10 min).

- **Phase 9b decisions (2026-12-12, two rounds of questions; mock-ups of four styles were shown in between):**
  - *The user's decisions:*
    - Styles: of Goodsell illustration, line art, sketch (pencil) and pastel, shown as mock-ups on the same SrTiO₃ cell next to today's Realistic and Toon, only **Pastel / flat** is built: soft colors lightened toward white, no shadows, thin lines in a darker shade of each color. The other three go to the optional list.
    - Pastel is a sub-style of STYLIZED: the LIGHT row keeps its three buttons, and with STYLIZED picked a choice of Toon · Pastel shows under it (and in Properties › General). A slider sets how far the colors are lightened (the mock-up's look by default); line width follows the existing Outlines setting.
    - SVG and PDF are new formats of *File → Export Image* (size, transparent background and DPI from the same window; `--image scene.svg|pdf` on the command line).
    - What is vector: atoms, bonds, the cell, polyhedra, lattice planes, arrows, labels and measurements, sorted by depth (painter's algorithm); isosurfaces, slices and volume rendering go in as embedded raster images.
    - Spheres follow the style: radial gradients in Realistic and Classic, hard-stepped tones in Toon, flat fills with darker-shade strokes in Pastel.
    - Labels and measurement text are real text (selectable and editable in vector editors).
    - Only what can be seen goes into the file: a GPU pass finds which shapes show; hidden ones are left out. Targets: the 8,640-atom demo under 2 s, a view of 1M atoms under 10 s.
  - *My decisions (to be detailed while building):*
    - Pastel in the raster shader: base color mixed toward white by the slider (0 to 1, default 0.5), lit as 0.94 + 0.06·(n·l), no ambient occlusion or shadows; the outline pass draws in the pixel's own color at half brightness instead of black. Settings keep the sub-style and the amount; projects keep them; `--lighting pastel` picks STYLIZED with Pastel, `--pastel 0.5` the amount. The path tracer is unchanged (RENDER replaces the lighting).
    - The vector writer extends the plot module's own `SvgCanvas` and `PdfCanvas` with radial and linear gradients, clipping, fill opacity and embedded images (SVG: base64 PNG; PDF: a Flate image XObject through `flate2`, already in the workspace). PDF text uses the standard Helvetica (no embedded fonts); SVG text names the interface font with a sans-serif fallback. No new dependencies.
    - Visibility: the picking pass (object IDs per pixel) is drawn at the export size, capped at 4096 pixels a side, and the IDs it holds are the shapes written. Every shape covering a visible pixel is itself visible, so painter's order over the visible set draws correctly.
    - Shapes: a sphere is a circle (an ellipse for displacement ellipsoids; pies as sectors); a bond half is the projected outline of its cylinder from the sphere's surface to the middle; polyhedron and plane faces are polygons with their opacity; cell edges and lines are strokes; arrows are a shaft and a cone. The sort key is the shape's depth at its center; bonds start at the sphere surfaces so they sort cleanly against their atoms.
    - Isosurfaces, slices and volume rendering are drawn without the other shapes into two RGBA layers split per pixel by depth against the vector shapes: the part behind them goes under the vectors, the part in front over them, so a surface in front of atoms stays in front.
    - Not in vector output: ambient occlusion, shadows and depth of field (a note in the Export window says so).
    - Tests: the files are well-formed (SVG parsed as XML, PDF cross-reference offsets checked), the visible set matches the ID buffer, painter's order on overlapping spheres and bonds, text comes out as text, both layers of an isosurface in the right place; the Pastel shader by headless pixel checks. Files checked by eye in a browser and a PDF viewer; README images.

- **Phase 9b results (2026-12-12):**
  - **Pastel** (`shading.wgsl`, `lighting.wgsl`): mode 3 of the lighting pass mixes the display color toward white by the slider and lights it as 0.94 + 0.06·(n·l); ambient occlusion and shadows are skipped (`RenderSettings::drawn_occlusion`, `drawn_shadows`), and the outline darkens the pixel's own color to 0.218 of its light, which reads as half as bright. `Stylize` (Toon, Pastel) and the amount live in `RenderSettings`, the Style panel's LOOK row, Properties › General, saved views and projects, and on the command line (`--lighting toon|pastel`, `--pastel`).
  - **Canvases** (`plot::paint`, `plot::svg`, `plot::pdf`): a `SceneCanvas` trait over the plot canvases adds Bézier paths, ellipses, radial and linear gradients shared by key, fill opacity, dashed strokes, embedded pictures and text with a halo. SVG: gradients in `userSpaceOnUse` with a matrix per shape, pictures as base64 PNG, `paint-order="stroke"` halos, sizes in points with the image's pixels as the view box. PDF: type 2 and 3 shadings clipped to the shape, ExtGState per opacity pair, image XObjects with soft masks, Flate-compressed content when the scale is not 1 (`flate2`, already in the workspace).
  - **Visibility** (`vector_image`): one render without anti-aliasing at the image's size (capped at 4096 a side) gives object ids and depth; spheres, bonds, arrows and mesh objects whose ids show are written. Lines are left out of that render and clipped against its depth (a sample per pixel, with a pixel's depth of slack), so cell edges stop at the atoms that hide them; atom labels are kept only where the point they hang at is not hidden (the view's labels are depth-tested the same way).
  - **Shapes:** spheres are circles, ellipsoids ellipses through the inverse of their matrix, pies a disc in the largest share's color with each other wedge's visible part (the lune between two meridians cut by the horizon) on it; a bond half is the hull of its two end discs from where it leaves the atom to the middle, with the contour left open at the middle; bonds under 3 pixels wide are lines and spheres under 2 pixels in radius plain circles in their mean color; arrows start where they leave their atom (a pass-through arrow is split in two); faces are merged per object, color and plane by edge cancellation, with their edges as lines; lines go in pieces of about 1 Å. Everything is sorted by the depth of its center (lines by their nearer end; bonds just in front of their atoms).
  - **Shading on the CPU:** ports of the view's realistic (GGX with the studio environment and AgX), classic, toon and pastel lighting give the gradient stops: spheres take 97 rings, each averaged over 32 points around it, toward a focus at the highlight (Toon: one ray away from the light, as bands); bonds take a linear ramp across their width; stops are thinned to those that differ by more than 2 levels. Contours fade where the view's do (a pixel of 0.08 to 0.3 Å).
  - **Surfaces:** isosurfaces, slices and volume rendering come from two transparent renders at the picture's size: one without the other shapes, kept only where shapes cover (it goes under them), and one in a new *holdout* mode of the lighting pass (shapes drawn into depth and cleared to the background's alpha, translucent meshes skipped), which goes over them.
  - **Changed while building:** labels use Hack in SVG and Courier in PDF (monospace, as in the view) instead of the interface font and Helvetica; their size is the font's em (the view's label size). Realistic and Classic gradients average rings rather than taking one ray. Pies became lunes on a base disc instead of flat sectors. The pictures are capped at 4096 pixels a side. Selection marks are left out of vector images (the box is greyed out for SVG and PDF).
  - **Checked by eye:** SVG files in Edge and PDF files through Windows' own PDF renderer, side by side with PNG exports of the same view: the four looks, labels and a measurement, a spin-polarized charge density's isosurfaces, ellipsoids, pies, polyhedra with a plane, arrows (on and through atoms) and a million atoms. The remaining difference is the ambient occlusion and shadows of Realistic, which are left out by decision. Found and fixed by these comparisons: labels 1.16 times too small (sizes are the em, not the font's height), cell edges drawn across their corner atoms (now clipped by depth), labels of atoms hidden behind others, pie wedges in the wrong place (flat sectors; now lunes), and arrows painted over their own atom (now from its surface).
  - **Measurements** (reference machine, release, `--offscreen`): the demo (8,640 atoms) at 1920×1080: 23,437 shapes, SVG in 0.1 s (9.1 MB), PDF in 0.2 s (2.9 MB) (target 2 s); 975,560 atoms at 1920×1080: 320,326 shapes, SVG in 0.5 s (36 MB), PDF in 0.8 s (13 MB) (target 10 s); the scene of a 48³ spin-polarized CHGCAR with isosurfaces and labels at 1000×800 in 0.2 s.
  - **Tried by hand in the window** (computer use): started in Pastel with *Export Image* open (`--lighting pastel --show export`): the LOOK row, SVG and PDF in the format list, with SVG picked the page size, the three notes, *Selection marks* greyed out and the size in units; an SVG (581 × 241 pt at 300 dpi) and a PDF exported through the save dialog and opened; the Pastel slider moved live from 0.5 to 0.9 in Properties › General, and TOON brought the shading controls back. The window takes no background clicks, so full control was used.
  - **Tests:** 597 (14 more than 9a): the Pastel shader by pixels (lightened centers, darker-shade edges, no AO or shadows), views and the command line keep the look, base64, affine maps and Bézier circles, hulls, edge loops, gradient stops and the CPU shading, the visible set from ids, painter's order with a hidden atom left out, SVG parsed as XML by a small checker (escaped text, labels of hidden atoms left out), the two surface pictures under and over the shapes, PDF text as `Tj` and sound cross-references with compressed content and an image; the raster export test skips SVG and PDF, which come from the scene.

### Release step — v0.3 with ready-made binaries *(moved up from Phase 10)*
- The v0.3 release; a Windows zip and a Linux package from GitHub Actions; installation in the README
- **Done when:** the program downloaded from the release page opens on Windows and Linux without installation. *(2026-12-13: Windows only for now; Linux was put off, see below.)*
- **Release step decisions (2026-12-13, two rounds of questions):**
  - *The user's decisions:*
    - Only a Windows package for now: a zip for 64-bit Windows. Linux (a tar.gz) is put off: this machine has no WSL or Docker to try it on. No macOS.
    - A workflow started by the tag: pushing `v0.3.0` makes GitHub Actions build the zip, try it on a clean machine and attach it to a **draft** release; I download the draft and try it; it is published only with the user's approval.
    - The program is not signed; the README explains Windows' first-start warning (*More info → Run anyway*) and how to check the zip with its SHA-256 hash.
    - Two programs in the zip: `mergen3d.exe` opens without a console window (double click, opening files); `mergen3d-cli.exe` is the same program with a console, for `--help`, `--offscreen`, `--video`, `--benchmark` and their output.
    - An icon for the window and for the exe: the MERGEN3D mark of the toolbar. The exe icon needs one new build-time package, `winresource` (MIT, used only when building for Windows).
  - *My decisions (to be detailed while building):*
    - The icon is drawn by code, not kept as an image file: one small rasterizer (`icon_art.rs`) is shared by the build script (which writes the `.ico`, 16–256 px, for the exe) and the program (the window and taskbar icons). The mark sits on a dark tile with rounded corners so it reads on light and dark taskbars; its lines get thicker at the small sizes.
    - `mergen3d.exe` is `mergen3d-cli.exe` with the subsystem field of its PE header set to *Windows* (`tools/pe_subsystem.py`): one build, no `unsafe`, the two files differ in two bytes. The version resource names the program MERGEN3D (Task Manager, file properties).
    - The C runtime is linked statically for the release (`+crt-static`), so the zip needs no Visual C++ redistributable.
    - The workflow checks that the tag matches the workspace version, builds with `--locked`, opens a structure and renders an image with both programs on Windows' software GPU (WARP), checks the subsystems and that no `VCRUNTIME140.dll` is imported, and writes the `.sha256` file next to the zip. The full tests are not run again: the tagged commit has passed CI on `main`.
    - Version 0.3.0 for every crate; CHANGELOG's "Unreleased" sections (the hardening round, 6a, 6b, the empty start, 7a–7d, 9a, 9b) become the v0.3.0 section, newest first, as in v0.2.0.
- **Release step results (2026-12-13; released as v0.3.0):**
  - **Icon** (`icon_art.rs`, `build.rs`): the mark on a tile of the chrome color with corners of 0.18 of the side, a margin of 0.14. Edges fall on whole pixels: the line is the toolbar's 0.078 of the mark rounded to an even width (at least 2 px) on even sides, so the ticks sit on pixel edges too; below 40 px of mark the dot is a square on whole pixels. 8×8 samples a pixel. The build script writes an `.ico` of nine sizes (16–256 px, PNG entries) and, through `winresource`, the version resource (ProductName and FileDescription *MERGEN3D*); the window gets the 32 px icon, the taskbar the 64 px one.
  - **Two programs:** `tools/winexe.py` sets the subsystem field of the PE header (`subsystem`), lists the imported DLLs (`imports`) and checks both (`check`: the subsystem, and no `vcruntime`/`msvcp`/`concrt`/`vccorlib` DLL). The ordinary build imports `VCRUNTIME140.dll`; with `+crt-static` only Windows' own DLLs remain.
  - **Workflow** (`release.yml`, on tags `v*`): the tag against `cargo metadata`'s version, `cargo build --release --locked` with `+crt-static`, the zip `mergen3d-<version>-windows-x64.zip` (both programs, README, CHANGELOG, both licenses) and its `.sha256`, then in a clean folder `winexe.py check` on both programs and an offscreen image of a COD CIF from each on WARP; then `gh release create --draft --verify-tag`.
  - **Tried here** with the workflow's steps on a `+crt-static` build: the zip is 21.9 MB; both programs pass `check` and render the image (exit 0); `mergen3d.exe` opened the user's `.traj` in a window with no console, with the icon in the title bar and on the taskbar (computer use, screenshots); Windows reads the 32 px icon from the exe and the version resource as set. Not tried: the workflow itself on GitHub (it runs at the tag), a clean Windows without the Visual C++ runtime (the imports show none is needed), Explorer's view of the icon by hand.
  - **Tests:** 610 (2 more than 7d: the icon's symmetry, colors and corners at nine sizes, and sharp lines up to 48 px); clippy, rustfmt and `cargo deny check licenses bans sources` clean.
  - **Released** (2026-12-13, at the user's word at each step): `3230c12` pushed, CI green on Windows and Linux; the annotated tag `v0.3.0` pushed; `release.yml` passed every step (the tag against the version, the build, the zip, both programs tried in a clean folder on WARP, the draft). The draft's zip (23.9 MB) was downloaded here: its SHA-256 matches the `.sha256` file; both programs pass `winexe.py check`; the version resource reads 0.3.0; `mergen3d-cli.exe --help` exits 0 and renders frame 300 of the user's `.traj` offscreen; `mergen3d.exe` opens it in a window with no console, the icon in the title bar and `v0.3.0` on the toolbar. Release notes and the title were set on the draft, then it was published as the latest release.

### Phase 10 — Polish → **v1.0**
- Command palette, shortcut editor, preferences; user guide, example gallery
- Profiling (Tracy), memory optimization; full installers if wanted (Windows MSI, Linux AppImage)
- **Done when:** the v1.0 release.
- **Split (2026-12-28, my decision, open to objection):** 10a command palette, shortcuts and preferences; 10b the deferred items marked "Phase 10" in §0.4 and benchmark tracking in CI; 10c user guide and example gallery; 10d packaging and v1.0.
- **Phase 10a decisions (2026-12-28, one round of questions)** — set aside the same day at the user's request and taken up again on 2027-01-01 with the same decisions:
  - *The user's decisions:*
    - The palette (`Ctrl+K`, or a click on the *Run command…* field) is a wide panel at the top middle of the window: group, command and shortcut on one row; a command that cannot run now is dimmed and says why.
    - It finds commands and content: every menu command, window, tool and drawing style, and also open tabs, recent files and selections of the open structure (*Select element Ti*).
    - Every shortcut can be changed: general keys, tools, playback and edit mode. A clash within the same context is reported; keys go back to their defaults one by one or all at once. The axis locks used while moving or turning atoms (X Y Z, A B C) stay fixed.
    - The program remembers recent files and the last folder (can be cleared and turned off), the window's size and place with the panel layout and rulers, view defaults for newly opened structures (style, light, background, colors; `.mergen` projects keep their own), and the interface scale (80–200 %).
  - *My decisions:*
    - One command table (`ui::commands`) feeds the menus, tooltips, shortcuts and palette; a command knows its label, group, default keys, the context its keys work in, whether it can run now (and why not) and what it does.
    - Keys match their modifiers exactly (`Shift+D` is not `D`). Contexts: always, viewing, editing, playback; two commands clash if their contexts can hold at the same time. Taking another command's key asks first and moves it, so no key does two things. `Ctrl+C`, `Ctrl+X` and `Ctrl+V` belong to text fields and cannot be used.
    - Settings are one JSON file, no new package: `%APPDATA%\MERGEN3D\settings.json` (Linux: `~/.config/mergen3d/`), or a `settings.json` next to the program if there is one, so the zip can be carried around. Only sections this run changed are written, over what the file then holds, so two open windows don't undo each other. A file that cannot be read is kept aside and the defaults are used.
    - `--offscreen`, `--video` and `--benchmark` never read it, so their results are the same on every machine; an option on the command line wins over the settings. `--settings FILE` uses another file, `--no-settings` none.
    - A file opened in a new tab starts with the view defaults instead of the shown tab's look (until now it copied the shown tab: my decision in 3b); a check in Preferences brings the old way back. Tabs made from the shown structure (a slab, a supercell) still copy its look.
- **Phase 10a results (2027-01-01; approved):**
  - **Command table** (`ui::commands`): 126 commands, each with a name for the settings file, group, label, search words, tooltip, default keys and context; `why_not` tells why it cannot run, `run` does it, `checked` marks switches. Menus, toolbar, tool strip and tooltips are built from it, so a changed key shows everywhere.
  - **Shortcuts** (`ui::shortcuts`): a `Keymap` of any number of keys per command, changed ones before defaults. Modifiers match exactly (egui's own matching lets an extra Shift through, so `Shift+S` used to pick the Select tool). A key that calls a command does not type into a field that takes the focus in the same frame. Held keys repeat only stepping commands.
  - **Palette** (`ui::command_palette`): every typed word has to begin a word (or the initials) of the name, group or search words; commands that can run come first, and with nothing typed the last six used. Sites are searched only when something is typed (at most 20,000), 200 rows are kept and only those in view are laid out.
  - **Settings** (`settings`, `app::remember`): sections `interface`, `recent`, `new_structures`, `shortcuts`, `window`; written 0.7 s after the last change and on closing, over what the file then holds and only if the text differs; numbers with the fewest digits that read back exactly. An unreadable file is kept as `settings-unread.json`. The window is put back only if its title bar can be reached on a screen that is there. The panel layout (`ui::layout`) is a tree of splits, tabs and floating windows; tabs it does not name go to their default place.
  - **Command line:** `--settings FILE`, `--no-settings`; `--show palette|preferences|shortcuts`; `--size`, `--lighting`, `--pastel`, `--style` and `--colors` win over the settings when given.
  - **Changed while building:** the toolbar drops its captions, then the projection buttons, then the axis buttons in narrow windows, and the status bar the GPU's name (they drew over themselves at 140 % and more). The palette also finds panels (*Show tab*).
  - **Tried by hand in the window** (computer use with full control; `Ctrl` shortcuts now reach the app): recording keys, a clash with its question and *Move*, the filter, the palette by keyboard and mouse (a command, a tab, *Select Element P*), *Open Recent* with a file that is gone, interface sizes up to 160 %, a floating panel, and the window's place, panels, look and shortcuts after closing and opening again. Found and fixed: pressing `Ctrl+N` in the editor was recorded as `Ctrl+ControlLeft` (egui reports modifier keys as keys); a floating panel came back in the corner (egui_dock does not tell its place, which is now read from egui); after a short list of matches the palette stayed that low.
  - **Tests:** 674 (35 more than 7e): every command listed once and found by its name, no default keys that clash, names written and read back, exact modifiers, keys spent in the same frame, a key moved between commands, the editor and palette driven by key events, settings written by two runs, unreadable files, layouts of other versions, windows off every screen; clippy, rustfmt and `cargo deny check licenses bans sources` clean.

### Optional packages *(2026-12-09)*
- Phase 6c (Bader, symmetry panel, robustness); MOs on the GPU and IR/Raman; the molecule builder and UFF; mmCIF, SHELX, .vesta; a Python API; MD analyses; opening from databases; Goodsell, line-art and sketch styles (9b). Only if the user asks, with their own decisions.

---

## 6. Quality and testing strategy

- **Unit and round-trip tests:** read → write → read for every format; undoing edits bit for bit; project round trips ✔
- **Property-based tests (proptest):** random crystals pass through all structure formats, the convex hull is tested with random points ✔; none yet for symmetry operations and cell transformations (tested with hand-picked examples in 5b)
- **Reference comparisons:** 300 CIFs from COD against spglib (space group, orbits, Wyckoff) ✔; diffraction, bond valence and Wulff against pymatgen (6a–6b) ✔; program outputs and inputs against ASE and cclib (8) ✔
- **GPU tests:** headless rendering (WARP / lavapipe / a real GPU) with pixel checks: depth, picking, transparency, isosurfaces, slices, volume rendering ✔. No automatic comparison with the `docs/images/` images (§0.4).
- **Benchmarks:** criterion (`core`: bonds, demo_scene; `io`: formats), measurements with `--benchmark` and `--offscreen`, timing tests with `--ignored`. CI only runs a short offscreen benchmark; regressions against the §3.3 targets are not caught automatically yet (§0.4, Phase 10).
- **Test corpus:** CIFs from COD ✔; 60 real files of DFT and quantum-chemistry programs on the developer's computer only (`tools/fetch_dft_files.py`; tests on them are skipped where they are missing, so CI runs the samples written for the repository) ✔
- **Trying by hand:** a demo at the end of every phase; since 5a, the list of what was tried by hand in the interface is in the phase results

---

## 7. Out of scope (for now)

- Python and CLI scripting (the architecture is ready; can be added later)
- macOS and Web versions (possible later thanks to wgpu)
- 3D model export (glTF/OBJ/STL), export to Blender
- Biomolecular representations (cartoon/ribbon, molecular surfaces)
- A Turkish interface
- Running DFT or MD (the program is not a computation engine; it prepares inputs and visualizes outputs)

---

## 8. Risks and mitigations

| Risk | Mitigation |
|---|---|
| Hardware ray tracing in wgpu is experimental | The path tracer is written with compute shaders and our own BVH; RT cores optional later |
| The variety of CIF dialects, broken files | A tolerant parser + a list of warnings for the user; testing with a large COD corpus |
| Tables of 1M rows slowing the interface | Virtual scrolling (only visible rows are drawn) |
| Large volumes exceeding GPU memory (600³ f32 ≈ 864 MB) | f16 textures, subsampling or regional loading |
| H.264 patents | Royalty-free AV1 + GIF built in; H.264 only through the system's ffmpeg |
| Dependency license compatibility | Automatic checks with `cargo-deny` in CI |

---

## 9. Open topics (discussed before the phase concerned starts)

1. ~~**Project name**~~ ✔ Resolved: **MERGEN3D** (Molecular & Electronic Rendering Graphics Engine); crates are `mergen3d-*`. Project file extension: `.mergen` (2026-12-05).
2. ~~**Performance measurement machine**~~ ✔ Resolved: RTX 3050 + i3-12100F (see §3.3)
3. ~~**Detailed interface layout**~~ ✔ Resolved: a VESTA-like layout (chosen from a design sketch with three options); built in Phase 0.
4. ~~**Default color scheme**~~ ✔ Resolved: Jmol/CPK; in Phase 2, the RasMol CPK scheme and per-element color and radius editing were added to Properties › Atoms (2026-12-05).
5. ~~**Visual identity (interface style)**~~ ✔ Resolved: of three sketches (A · Sky, B · Glass, C · Instrument), **C · Instrument** was chosen and built (`crates/app/src/ui/theme.rs`, `widgets.rs`).
   - Look: graphite surfaces, 1 px lines, 2 px corners, cyan accent `#3FD0C9`; measurements in orange.
   - Elements: uppercase mono headings, numbered sections (01 STYLE…), underlined tabs, segmented buttons, a tool strip with shortcut letters, a document strip.
   - 3D view: Å rulers, corner readouts (HUD), a framed axis compass.
   - Fonts: egui's defaults stay (no extra font was downloaded).
   - Panels: the egui_dock drag-and-drop layout is kept, only restyled.
   - Features with nothing behind them yet (document tabs, the Ctrl K command palette, RENDER, the measurement readout) are shown disabled; their tooltips say which phase they come in. (The measurement readout started working in 3a and document tabs in 3b; the rest are in §0.1.)
   - **Approval (2026-12-05):** the Instrument look was approved.
6. ~~**Phase 5c — Surfaces**~~ ✔ Resolved (2026-12-07): all questions were answered with the recommended options, and the three small items from 5b also moved into 5c; see §5 "Phase 5c decisions".
   - Interface: a fourth *Surface* tab in the Transform window, or a separate window?
   - Slab: thickness by layer count or Å (both?); choosing the termination (a list of all distinct cuts); symmetric and stoichiometric slab options; where the vacuum goes (slab centered or at the bottom); the symmetry of the result (P1, or searched again).
   - Heterostructure (ZSL): largest area, strain tolerance (%) and angle limits; which layer is strained; one structure as the result (to be recommended) or two phases.
   - Adsorption: choosing surface atoms (the top X Å or visibility), site kinds (top, bridge, hollow fcc/hcp).
   - A ready adsorbate list (e.g. H, O, N, C, OH, H₂O, CO, CO₂, NO, NH₃, CH₄, O₂, H₂) and taking a molecule from an open tab; binding atom, height, rotation.
   - Fixing the bottom layers: a z threshold or a layer count.
   - Small items from 5b into 5c (the Reduce preview box, resetting fields after Apply, keeping columns in standard cells)?
7. **Roadmap** (asked when 5c was approved, 2026-12-08):
   - ~~Pushing 5b to GitHub and the timing of v0.2.0~~ ✔ The user said "push now and v0.2.0"; 5b and 5c were pushed and v0.2.0 was released.
   - ~~Phase order: 6 or 7 first?~~ ✔ Phase 6 (2026-12-08). The user asked for a proposal consistent with what was built: Phase 6 builds on the data already there (XRD and structure factors from structures, Bader from Phase 4's grids, Wulff from 5c's surface code, BVS from Phase 2's parameters), closes the disabled items in the Analysis menu and 5c's dipole gap, and can be validated locally; Phase 7 (then DFT outputs) depends on outside data, and relaxation steps make sense with the timeline of Phase 8 (then animation). The user said "Yes, like this".
   - ~~Where the deferred items go~~ ✔ The user first asked for a priority order and accepted the one offered (2026-12-08): (1) interface items never tried by hand, (2) cargo-deny advisories, (3) `--offscreen` edits → a short hardening round before Phase 6; (4) keeping selections and hidden atoms, (5) a memory guard, (6) oxidation states from BVS, (7) symmetry work → Phase 6; (8) real VASP files → the start of Phase 7 (now Phase 8); (9) ZIP64 → Phase 8 (now Phase 7); (10) 8K export speed → Phase 9; (11) coverage in adsorption and lateral shift in heterostructures → if wanted, otherwise Phase 10; (12–14) performance polish, small limits and infrastructure → Phase 10.
8. ~~**Phase 6 — Scientific analysis**~~ ✔ Resolved (2026-12-08): two rounds of questions, every answer the recommended option; see §5 "Phase 6 decisions".
   - Sub-phases and order; plots as our own drawing or egui_plot; what XRD is validated against; where results go (a tab or a window).
   - 6a: experimental pattern formats; plot export formats; extra XRD physics (thermal factors, Kα2, preferred orientation, anomalous scattering); when pymatgen is installed.
9. ~~**Phase 6b — Structure analysis and Wulff**~~ ✔ Resolved (2026-12-08): two rounds of questions, every answer the recommended option; see §5 "Phase 6b decisions".
   - Where the Wulff shape goes (a vector drawing in a tab or a 3D document); the source of oxidation states; the source of BVS parameters (Brese–O'Keeffe or bvparm2020); CShM.
   - How coordination is determined (bond rules or something like CrystalNN); entering Wulff surface energies; the form of the RDF.
10. ~~**Phase 6c — Bader, symmetry panel and robustness**~~ ✔ Resolved (2026-12-09): two rounds of questions, all chosen options the recommended one (symmetrizing was not chosen); see §5 "Phase 6c decisions". The same day the user set 6c aside for now.
   - Bader: method and validation, reference field and valence, where results go and the 3D display.
   - Symmetry: where the tolerance lives and what it covers; magnetic space groups, layer groups, symmetrizing.
   - Robustness: memory guard, keeping selections and hidden atoms, a BVS guess for the slab dipole.
11. ~~**Phase order (after Phase 6)**~~ ✔ Decided (2026-12-09). The user first asked for a comparison of MERGEN3D with other programs (VESTA, OVITO, VMD, Mercury, Materials Studio, Avogadro, Jmol, GaussView) and a list of gaps, then gave the new order: Phase 7 time series, Phase 8 DFT and quantum-chemistry outputs (lean: no MO computation, spectra or UFF), Phase 9 path tracer, a release step (v0.3 with ready-made binaries), Phase 10 command palette, guide and example gallery. Computation-heavy work is on the optional list (§0.3).
12. ~~**Plan language and the start screen**~~ ✔ Decided (2026-12-09, the user's request): this plan was translated from Turkish into English and brought up to date; the window starts empty, and the demo structure opens only when asked for (`--demo`, `--supercell` without a file, the Structure panel) — for benchmarks and tests.
