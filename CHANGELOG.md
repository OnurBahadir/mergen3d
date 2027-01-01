# Changelog

Each release closes a development phase of [PLAN.md](PLAN.md). Measurements are from the
reference machine: RTX 3050 8 GB, i3-12100F, Vulkan.

## Unreleased

### Phase 8: DFT and quantum-chemistry files

#### Program outputs
- The outputs of VASP (`vasprun.xml`, `OUTCAR`), Quantum ESPRESSO (`pw.x`), CASTEP
  (`.castep`), FHI-aims, Gaussian and ORCA open like structure files, compressed too. They
  are recognized by what they say, whatever they are called.
- A file opens at its last structure. Relaxations and molecular dynamics play on the
  strip under the 3D view, so trails, unwrapping, the MD view, videos and *Save Trajectory
  As* work on them.
- The new **CALCULATION** tab tells how the run ended and what was calculated, lists every
  step's energy, change, largest force, pressure, moment and electronic iterations, and
  plots energy and largest force against the step. A click on a row or in the plot goes to
  that step; **CSV…** and **Plot…** save both.
- Energies are in eV (extrapolated to zero smearing, as ASE takes them) and also in hartree
  for Gaussian and ORCA; forces in eV/Å, pressures in GPa. Forces and moments can be drawn
  as vectors.
- Vibrational modes from VASP, Gaussian and ORCA move in the **MODES** tab, molecules
  without a cell included.
- A file cut short by a run that stopped or still goes on opens with the steps it has.

#### Program inputs
- Input of `pw.x`, CASTEP `.cell`, FHI-aims `geometry.in`, Gaussian `.gjf` and ORCA `.inp`
  open as structures, and *Save Structure As* writes them. A structure that came from an
  input file of the same program goes back into it with the cutoffs, k-points, method and
  comments kept; otherwise the values to choose are marked as placeholders.

#### Command line
- `--steps steps.csv` and `--steps-plot steps.svg` save the steps' table and plot; `--frame`
  picks a step and `--mode 1:7` a vibrational mode of an output file.

#### Checked
- 51 real output files: the steps, energies, forces, stresses, moments and modes of the 48
  that ASE or cclib can read agree with theirs, but for two files that ASE reads in part or
  wrongly. 52 input files agree with ASE. Real CHGCAR, LOCPOT and ELFCAR files,
  spin-polarized and non-collinear ones too, agree with an independent reading.

### Phase 10a: command palette, shortcuts and preferences

#### Command palette
- `Ctrl+K`, or a click on the **Run command…** field, opens a panel at the top of the window
  that finds and runs every command: menu items, windows, tools, drawing styles, panels. It
  also finds the open tabs, the recent files and selections of the open structure (*Select
  Element Ti*, sites, Wyckoff positions).
- Words may be typed in any order and cut short (`exp im` finds *Export Image*). Each row
  shows the command's keys; a command that cannot run now is dimmed and says why.

#### Shortcuts
- Every shortcut can be changed in **Edit → Preferences… → Shortcuts** (also **Help →
  Shortcuts**): click a key and press the new one, add a second one, or take one off. A key
  that another command has is moved only after asking. Keys go back to their defaults one by
  one or all at once; the filter finds commands by name or key.
- Menus, tooltips, the tool strip and the palette show the keys as they are set.
- Shortcuts match their modifiers exactly: `Shift+S` no longer picks the Select tool.

#### Preferences and what is remembered
- **Edit → Preferences…** (`Ctrl+,`) has the interface size (80 to 200 %, also `Ctrl` with
  `+`, `-` and `0`), what is remembered, and the look of newly opened structures: style,
  light, projection, background and element colors, set there or taken from the structure
  shown.
- **File → Open Recent** lists the last 12 files, and file dialogs start in the last folder;
  both can be cleared and turned off.
- The window opens where it was closed, with the same size, panels and rulers.
- A file opened in a new tab starts with the look of new structures; it used to copy the tab
  shown, and a check in Preferences brings that back. Projects keep their own look.
- The settings are one readable file, `%APPDATA%\MERGEN3D\settings.json` (Linux:
  `~/.config/mergen3d/settings.json`), or a `settings.json` next to the program.
  `--settings FILE` uses another file and `--no-settings` none. `--offscreen`, `--video` and
  `--benchmark` never read it, and command-line options win over it.

#### Fixed
- The toolbar and the status bar no longer draw over themselves in a narrow window: captions
  give way first.

## v0.4.0 — Phase 7e: molecular-dynamics analysis

The fourth release analyses molecular-dynamics runs, and fixes two faults of playing
trajectories: atoms at the cell's faces that came and went, and files of many small frames
that took a minute to open. As before, a zip for 64-bit Windows
(`mergen3d-0.4.0-windows-x64.zip`) is on the release page; Linux and macOS build from
source. Every crate is at version 0.4.0.

### Phase 7e: molecular-dynamics analysis

#### The MD view
- The Analysis tab has an **MD** view for the trajectory shown (**Utilities → Molecular
  Dynamics…**): potential and total energy, temperature, the lengths of every kind of bond
  (mean and range) and every measurement of the 3D view against time, one plot above the
  other on one time axis. A line marks the frame shown and a click goes to a frame.
- Averages are taken over a range of frames, typed or dragged in the plot, so the time a run
  takes to settle can be left out.
- **MSD:** the mean squared displacement per element, averaged over every start or from the
  first frame, in space, in the a–b plane or along its normal; the diffusion coefficient
  from a line fitted over the times you set, and a note instead when the atoms only vibrate
  in place.
- **RDF:** the radial distributions averaged over the range.
- Tables save as CSV, plots as SVG, PDF and PNG.
- Velocities are read from ASE trajectories (momenta and masses), extended XYZ (`momenta`,
  `vel`, `velo`, `velocities`) and LAMMPS dumps (`vx vy vz`, `ITEM: UNITS`). When a file
  does not say their unit, it can be picked.

#### Command line
- `--md`, `--md-plot`, `--md-range`, `--msd`, `--msd-plot`, `--msd-directions`,
  `--msd-start`, `--md-rdf` and `--md-rdf-plot`.

#### Fixed
- Atoms at the cell's faces no longer vanish and come back while a trajectory plays. They
  keep the copies they have in the first frame until they move more than 2 Å (or a quarter
  of the cell) away. This costs 3 ms per frame for 195,112 atoms; saved trajectories keep
  the file's positions.
- Finding the frames of a run with many small frames took far too long, as every frame
  counted the line ends of megabytes after it: 100,000 extended XYZ frames of 8 atoms now
  take 0.1 s instead of 65 s.

#### Checks and speed
- On a 701-frame Langevin run of 120 atoms (ASE), energies, temperatures, bond lengths, a
  measured distance, displacements and running coordination numbers agree with an
  independent numpy script to the digits written. The run is read in 47 ms.
- A run of 100,000 frames of 8 atoms is read for the view in 2 s and drawn with four plots
  at 200 frames per second.

## v0.3.0 — Phases 6, 7 and 9: analysis, time series and path tracing

The third release adds diffraction and structure analysis (Phase 6), time series (Phase 7:
trajectories and playback, video and camera keys, vibrational modes, ASE trajectories) and
a path tracer with the Pastel look and vector images (Phase 9). It is the first release
with a ready-made program: a zip for 64-bit Windows. The phases are listed newest first.

### Ready-made program for Windows

- `mergen3d-0.3.0-windows-x64.zip` on the release page: unzip it and run `mergen3d.exe`;
  nothing is installed and no Visual C++ runtime is needed (the C runtime is inside the
  exe). `mergen3d.exe` opens without a console window; `mergen3d-cli.exe` is the same
  program with a console, for the command line (`--help`, `--offscreen`, `--video`,
  `--benchmark`).
- An icon for the program, its window and the taskbar: the MERGEN3D mark of the toolbar
  on a dark tile, drawn by code at every size from 16 to 256 px (sharp lines at the small
  ones).
- The program is not signed, so Windows asks once before it first runs (*More info → Run
  anyway*); the `.sha256` file next to the zip checks the download. Linux and macOS build
  from source.

#### Development

- `release.yml`: a tag `v*` makes GitHub Actions check the tag against the version, build
  the zip (`--locked`, static C runtime), try both programs in a clean folder on Windows'
  software GPU and attach the zip and its SHA-256 to a draft release, which is published
  by hand.
- `tools/winexe.py` sets an exe's subsystem (how `mergen3d.exe` is made from
  `mergen3d-cli.exe`), lists the DLLs it imports and checks both.
- The icon is drawn by `icon_art.rs`, which the build script shares to write the `.ico`;
  the exe's version resource names it MERGEN3D. One new build-time package:
  `winresource` (MIT).
- Every crate is at version 0.3.0.

### Phase 7d: ASE trajectories

Asked for after Phase 9: ASE's `.traj` files did not open.

#### ASE trajectories
- `.traj` files (the binary ULM files of `ase.io.Trajectory` and `ase.io.write`) open and
  play like the other trajectories: positions, the cell (a zero cell is none) and pbc of
  every frame. The file's table gives every frame's place at once; frames that repeat the
  header must have the same atoms, else the trajectory ends before them, as in the other
  formats. Older `AFFormat` files, big-endian arrays, float32 and int32 arrays, compressed
  files (`.traj.gz` and the others) are read too; a file of one frame opens as a structure.
- `FixAtoms` and `FixCartesian` become selective dynamics; other constraints are named in
  the Log. Old pickle trajectories and other ULM files (such as GPAW's) are refused with the
  reason.
- Runs of ASE's molecular dynamics give the step of each frame and the time step: *Δt*
  fills in by itself, so the strip reads fs or ps.
- **Save Trajectory As** and `--save-trajectory run.traj` write ASE trajectories as ASE
  lays them out: ASE reads them back and can append to them. Fixed atoms go in as
  `FixAtoms`, or `FixCartesian` when fixed along some axes only.

#### Energies
- The energy of each frame (ASE trajectories; extended XYZ `energy=`) is shown in the strip
  after the time and the step (`E -705.926 eV`) and written into the video's corner with
  *Time label*.
- Fixed: saving a trajectory as extended XYZ gave every frame the first frame's energy; each
  frame now keeps its own.

#### Checks and speed
- A user's 300 K Langevin run (120 atoms, 701 frames, ASE 3.29) reads as ASE reads it, bit
  for bit (positions, cells, energies); written again, ASE reads the same back, and appends
  to it. `tools/ase_traj.py` makes the reference and does the comparisons.
- 1,026,895 atoms, 24 frames (600 MB): opened in 56 ms, frames found in 0.3 ms, a frame
  decoded in 13.5 ms (28 ms from an XDATCAR); 19 frames/s with *Keep bonds*.

### Phase 9b: pastel look and vector images

The second part of Phase 9 (rendering for papers and covers).

#### Pastel
- *Stylized* lighting has two looks: **Toon** (banded shading, black contours, as before)
  and **Pastel**: soft colors lightened toward white, no shading or shadows, outlined in a
  darker shade of each color. Pick them under LIGHT in the Style panel or in
  **Properties › General**; the *Pastel* slider sets how light the colors get (0.5 by
  default) and *Outlines* the lines.
- Projects keep the look and the lightness.

#### Vector images
- **Export Image** writes SVG and PDF too. Atoms, bonds, the cell, polyhedra, lattice
  planes, arrows, measurements and labels become shapes, painted back to front;
  isosurfaces, slices and volume rendering go in as pictures, one under the shapes and one
  over them, so a surface in front of the atoms stays in front.
- Only what can be seen is written: a picture of object ids finds it, so a view of a
  million atoms writes the atoms on its surface. Lines are clipped where atoms hide them.
- Shapes follow the lighting: gradients in Realistic and Classic, stepped tones in Toon,
  flat fills with darker lines in Pastel. Ambient occlusion, shadows, depth of field and
  selection marks are left out (the window says so).
- Labels and measured values stay text (Hack in SVG, Courier in PDF), with their halo;
  labels of atoms that other shapes hide are left out, as in the view.
- The dpi sets the page: a pixel of the image size is 72/dpi points.

#### Command line
- `--lighting pastel` (and `toon`, the same as `stylized`), `--pastel 0.7`;
  `--image scene.svg` or `scene.pdf` with `--offscreen` (or `--image-format svg|pdf`).

#### Speed (reference machine)
- The 8,640-atom demo at 1920×1080: 23,437 shapes, SVG in 0.1 s (9.1 MB), PDF in 0.2 s
  (2.9 MB).
- 975,560 atoms at 1920×1080: 320,326 shapes, SVG in 0.5 s (36 MB), PDF in 0.8 s (13 MB).

### Phase 9a: path tracer

The first of two parts of Phase 9 (rendering for papers and covers).

#### Path tracing
- **RENDER** on the toolbar turns the 3D view into a path-traced picture that adds samples
  while the view is still and starts over when it changes (256 by default, *Stop at*); the
  window keeps responding. Lines, slices, volume rendering, labels and marks are drawn over
  it as in the ordinary view.
- The **Render** window (also **File → Render Image…**) sets the light, the materials, depth
  of field, the bounces and denoising, and renders an image of *Export Image*'s size and
  format (PNG, TIFF, EXR; a transparent background too) in tiles.
- Light: *Studio* (soft key light and fill, turning with the camera), *Sky* with a sun,
  *Gradient*, or an HDR image of your own (`.hdr`, `.exr`); intensity, turn, and the
  surroundings shown behind the scene if wanted.
- Materials for atoms, bonds, polyhedra and lattice planes, isosurfaces and arrows: matte,
  glossy, metal or glass, each with a roughness; single elements get their own in
  **Properties › Atoms**.
- A denoiser of our own smooths the noise along surfaces, guided by color, normal and
  depth, and keeps edges sharp.
- Projects keep the render settings (an HDR image by its path).

#### Command line
- `--render` path traces the 3D view in the window, or `--image` with `--offscreen`;
  `--samples`, `--bounces`, `--environment studio|sky|gradient|FILE`, `--no-denoise`,
  `--aperture`, `--focus`; `--show render` opens the Render window. Offscreen runs print the
  hierarchy's size and build time and the samples per second.

#### Speed (reference machine)
- The 8,640-atom demo at 1920×1080 with 256 samples in 13.8 s; at 3840×2160 with 1,024
  samples in 202 s.
- The preview of the demo: 40.7 samples per second in a 1211×503 view (12 at 1080p).
- 975,560 atoms: the hierarchy of 4.5 million shapes in 0.96 s, 11.1 samples per second
  at 1080p.

#### Development
- A new crate, `mergen3d-pathtracer`: a SAH bounding volume hierarchy built in parallel, a
  WGSL compute kernel and an à-trous denoiser; rays are traced in software, so it runs on
  every adapter. No new dependencies.
- `crates/pathtracer/tests/gpu.rs`: white objects of every material vanish in a white
  surrounding, shapes cover their outlines, and denoising cuts a 4-sample image's error
  against a 256-sample one by more than 40 %.
- 583 tests (17 more than 7c).

### Phase 7c: vibrational modes

The last of three parts of Phase 7 (time series).

#### phonopy files
- phonopy's `band.yaml`, `mesh.yaml` and `qpoints.yaml` (also compressed, and other YAML
  files phonopy wrote, by their content) open like structure files and show the primitive
  cell. A `qpoints.yaml` takes its cell from a `phonopy.yaml`, `phonopy_disp.yaml`,
  `band.yaml` or `mesh.yaml` of the same run beside it; lengths in Bohr become Å.
- Frequencies are read at once, eigenvectors only for the q-point asked for, so a large
  mesh opens quickly: 0.19 s for a 158.5 MB `mesh.yaml` of 64,000 q-points.

#### The MODES tab
- A new tab of the bottom panel lists the q-points (labels and distances of the band path,
  or the mesh's weights) and the bands of the one picked, in THz, cm⁻¹ or meV; imaginary
  frequencies show as `1.503i`, degenerate sets as `×2`, `×3`. A file without
  eigenvectors says how to get them.
- A click on a band shows the mode moving: one period, looping on the playback strip (which
  reads the phase angle), in the smallest diagonal supercell its q repeats in. The
  displacements are phonopy's MODULATION (checked against phonopy to 7·10⁻¹⁰ Å).
- The largest displacement (Å), the phase, the frames of a period and a larger supercell
  are set in the tab; arrows show each atom's displacement and move with it. *Keep bonds*
  keeps the bonds of the cell at rest. **REST CELL** shows the primitive cell again.
- A mode plays like a trajectory: camera keys, Export Video and Save Trajectory As work.
- Each tab keeps its modes; projects (format 6) keep the file's path, the mode shown, its
  settings and its place in the period, and make the mode again on opening.

#### Command line
- `--mode Q:BAND` (from 1), `--mode-amplitude`, `--mode-phase`, `--mode-frames`,
  `--mode-supercell AxBxC`; with `--offscreen` and `--video` a mode becomes a video, with
  `--save-trajectory` a file of its period. `--tab modes` brings the tab to the front.

#### Fixes
- Projects keep the absolute path of a trajectory given on the command line by a relative
  one, so they open from any folder.

#### Development
- `crates/io/tests/phonopy.rs` compares modulated supercells, frequencies and q-point
  lists with files phonopy 4.14 wrote for rock salt, wurtzite and an unstable CsCl model
  (`tools/phonopy_reference.py`). YAML is read by a small parser of our own; no new
  dependencies.
- 566 tests (28 more than 7b).

### Phase 7b: video and camera keys

The second of three parts of Phase 7 (time series).

#### Video
- **File → Export Video…** (and VIDEO… on the playback strip) renders a trajectory, a
  turntable or a camera move as an AV1 MP4 (built in, with rav1e and an MP4 writer of our
  own), a GIF, numbered PNG images, or an H.264 MP4 when ffmpeg is on the path. Size,
  frames (first, last, every n-th), frames per second, quality, a corner label with the
  frame, time and step, and the selection marks can be set.
- Every frame is rendered like an exported image, at full quality, and encoded on another
  thread while the window keeps responding. A progress window shows the time left; *Stop*
  keeps a valid video of the frames made. The frame shown and the view come back
  afterwards.

#### Camera keys
- ◆ KEY on the strip (or `K`) keeps the view at the frame shown. Keys are diamonds on the
  slider: a click goes there, a drag moves the key, a right click deletes it. The camera
  moves smoothly between keys and eases in and out at the ends.
- A turntable turns the view by a number of degrees around the vertical over the timeline,
  on top of the keys. *Camera follows the keys* can be turned off to look around.
- **View → Camera Animation** shows the strip without a trajectory, for a camera move of a
  set number of frames (120 by default).
- Each tab keeps its keys; projects save them with the turntable and the camera
  animation.

#### Saving trajectories
- **File → Save Trajectory As…** writes an XDATCAR, an extended XYZ or a LAMMPS dump: all
  frames or a range with every n-th, unwrapped positions if asked.

#### Command line
- `--video` (with `--offscreen`; `.mp4`, `.gif` or `.png`), `--video-codec av1|h264`,
  `--video-size`, `--video-fps`, `--video-quality`, `--video-length`, `--frames F:L:N`,
  `--turntable`, `--time-label`; `--save-trajectory` saves the frames and exits without a
  window.

#### Fixes
- A long status message is shortened to the room the readouts leave; it ran over them.

#### Development
- New dependencies: `rav1e` (BSD-2, without its assembly, so no nasm is needed) and `gif`
  (MIT).
- An AV1 frame of a 320-atom run takes 202 ms at 1280x720 (rav1e's fastest preset, one tile
  per thread); a 1920x1080 frame of 1,026,895 atoms takes 779 ms with *Keep bonds*, 284 ms
  of it rendering. A 480x270 GIF frame takes 14 ms.
- 538 tests (18 more than 7a).

### Phase 7a: trajectories and playback

The first of three parts of Phase 7 (time series).

#### Reading trajectories
- VASP XDATCAR (fixed-cell and NPT runs, the header repeated before each block), LAMMPS
  dumps (`dump atom` and `dump custom`: wrapped, scaled or unwrapped coordinates, image
  flags, an `element` column, orthogonal and triclinic boxes), XYZ and extended XYZ files
  of several frames, and VASP NEB folders (`00`, `01`, …; CONTCAR, else POSCAR) open as
  trajectories; compressed ones too.
- The first frame shows at once; the frames are found by one pass over the file in the
  background, then read from disk as they are needed with positional reads and decoded in
  parallel, so a trajectory larger than the memory plays. Every frame holds the same
  atoms in the same order; the cell may change.
- LAMMPS atom types get their elements from the dump's `element` column, else from the
  masses of a data file in the same folder, else from a dialog in the window or
  `--lammps-types`.
- LAMMPS data files open and save as structures (atom styles atomic, charge, full,
  molecular, bond and angle; written as atomic, with bonds when there are any).

#### Playback
- A strip under the 3D view while a trajectory is shown: first, previous, play/pause, next
  and last frame, the frame and the count, a slider, the time and the file's step, frames
  per second, LOOP, ONCE or BOUNCE, and an options popup. `Space` plays and pauses, `←` and
  `→` step a frame (`Shift`: 10). Each tab keeps its own playback.
- Frames are prepared ahead of the one shown by a worker thread, within a memory budget.
  Bonds are found again for every frame, or with *Keep bonds* the first frame's bonds are
  kept and only the atoms move. Polyhedra, hydrogen bonds, vectors, labels and
  measurements follow the frame; the panels catch up when playback pauses.
- *Unwrap* lets atoms leave the cell along continuous paths, from the file's image flags or
  counted frame by frame. *Trails* draw where the selected atoms were over the last frames,
  in their color, fading into the background. *Steps between frames* smooth slow playback;
  *Δt* turns steps into fs or ps.
- The selection and hidden atoms stay with their atoms from frame to frame. Editing a
  frame, or drawing a phase over it, keeps that frame as a structure of its own.
- **File → Open NEB Folder…**; the open dialog lists trajectories.

#### Projects
- Project version 5 keeps a trajectory's path, the frame shown and the playback settings,
  with the frame itself as a record, and opens the trajectory again at that frame; if it
  has moved, the saved frame is shown. The trajectory is not copied into the project.
- Projects write ZIP64 when an entry or the archive passes 4 GiB, so volumetric data over
  4 GiB can be saved.

#### Command line
- `--frame`, `--play`, `--fps`, `--repeat loop|once|bounce`, `--between`, `--dt`,
  `--unwrap`, `--keep-bonds`, `--trail` and `--lammps-types 1=Ti,2=O`; a NEB folder can be
  named like a file. With `--offscreen`, a trajectory is indexed and its frame drawn, and
  `--play` prints how fast frames are prepared.

#### Fixes
- The status bar's tool hint is shortened to the room the readouts leave; a long hint
  overlapped the GPU readout.

#### Development
- A 1,026,895-atom XDATCAR of 24 frames (912 MB) opens in 178 ms, its frames are found in
  418 ms (2.2 GB/s) and a frame decodes in 28 ms. A frame is prepared in 282 ms with bonds
  found again (3.6 frames/s) and in 47 ms with *Keep bonds* (14.2 frames/s; 16.4 shown in
  the window at 30 fps asked). The large-file test is `crates/io/tests/large_trajectory.rs`
  (run with `--ignored`).
- Trajectories are read with positional reads rather than memory mapping, which would need
  unsafe code.
- 520 tests (30 more than the empty start).

### Empty start

- The window starts empty, with a "No structure" tab and a note in the 3D view (Ctrl+O
  opens a file, Ctrl+N makes a new structure); the first file opened or structure made
  takes that tab. A file that fails to open at start leaves the empty window rather than
  the demo.
- The SrTiO3 demo supercell opens with the new `--demo`, with `--supercell` without a file,
  or with *Show demo* in the left panel; the same goes for `--offscreen` without a file.
- PLAN.md is in English and follows the new phase order: time series next (Phase 7), then
  DFT and quantum-chemistry outputs (Phase 8), the path tracer (Phase 9), a release with
  ready-made binaries and v1.0 (Phase 10). The message for multi-frame files and the
  Symmetry menu item's tooltip were brought in line.
- 490 tests (1 more: when the window starts empty and when it shows the demo).

### Phase 6b: structure analysis and crystal shapes

The second of three parts of Phase 6 (analysis).

#### Sites, bond valence and distortion
- `mergen3d-analysis` computes bond-valence sums over the pairs within 4 Å that pymatgen
  counts (one of the two elements in O'Keeffe and Brese's electronegative list, the more
  electronegative atom taking the valence as negative), with R₀ of each pair from Brese and
  O'Keeffe's element parameters, and estimates
  oxidation states as pymatgen's BVAnalyzer does: equivalent sites alike, the most likely
  charge-neutral assignment by the ICSD statistics, distances × 1.015 for GGA-relaxed
  structures. The tables are generated from pymatgen's data files (MIT licence, cited in
  the source).
- Polyhedra measure their bond angle variance (Robinson) and effective coordination number
  and weighted mean bond length (Hoppe's ECoN), beside the distortion index, quadratic
  elongation, volume and shape they had.

#### Radial distributions
- Partial g(r) of every element pair, normalized by the number density, and their total
  weighted by concentrations; occupancies weigh atoms and pairs. Gaussian smoothing, range
  and step; running coordination numbers n(r), counted before smoothing. Molecules and slabs
  give pair counts per Å.

#### Crystal shapes
- Wulff shapes from face families and surface energies (J/m² or eV/Å²): families spread over
  the space group's rotations and the inversion, the shape is the intersection of their
  half-spaces (a convex hull of the dual points), with its faces, edges and vertices; each
  family's faces, area and share, the area-weighted energy, shape factor, anisotropy and
  radius of equal volume, as pymatgen's WulffShape gives them. A family that symmetry
  already made from an earlier row keeps the earlier energy and is marked; of parallel
  planes, such as (100) and (200), the one with the lower energy bounds the shape.
- Surface energies are read from and written to text files: `h k l energy` per line,
  separated by spaces, commas, semicolons or tabs, with comments and a header naming the
  unit.

#### Plots
- Filled polygons on the screen and in SVG, PDF and PNG files; plots without axes, drawn at
  an equal scale, and in square files.
- Legends sit in a box of their own, in the top corner where fewer data run (so rising
  running coordination numbers no longer pass under them), and continue in more columns
  when the plot is too short for one.

#### Analysis panel
- An **Analysis** tab in the bottom panel, opened by **Utilities → Coordination & Bond
  Valence…**, **Radial Distribution…** or **Crystal Shape (Wulff)…** (no longer greyed out),
  with **Sites**, **RDF** and **Wulff** views. Sites and distributions are computed in the
  background and again after an edit, only for the view shown.
- Sites: one row per site with its Wyckoff position (multiplicity of the standard cell, also
  in a supercell), coordination, neighbours, bond lengths, bond-valence sum, oxidation state
  and difference, ECoN and the polyhedron measures; the global instability index; each
  element's oxidation state can be set; the bonds of the selected row; a double click
  centers the 3D view on the site; **CSV…**.
- RDF: range, step and smoothing; g(r) or n(r); the pairs shown; the pointer reads the
  curves, the wheel zooms, a drag pans; **Plot…** and **CSV…**.
- Wulff: the families' table (h k l γ, remove, families repeated by symmetry marked),
  **+ Add**, **Low-index**, **Open…**, **Clear**, labels on or off; the shape turned by a
  drag, its faces in their family's colors and shaded, labelled where they face the viewer,
  with the lattice axes; the families' areas, clicking one outlines its faces; the shape's
  measures; **Plot…**, **Energies CSV…** and **Table CSV…**.

#### Command line
- `--sites`, `--rdf`, `--rdf-plot`, `--wulff-plot` and `--wulff-table` write the files of
  the structure after the edits, in the window and with `--offscreen`, with their times;
  `--gga`, `--rdf-max`, `--rdf-step`, `--rdf-sigma`, `--rdf-pairs`, `--rdf-n`, `--wulff`
  and `--wulff-unit` set them up, and the panel in the window, opened on the view they are
  about. `--tab analysis` brings the panel to the front.

#### Development
- Bond-valence sums and oxidation states match pymatgen's BVAnalyzer on 60 COD structures:
  the sums to 10⁻⁶, the oxidation states of 48 structures (1,250 atoms) exactly, the other
  12 refused by both. Wulff shapes of 9 crystals (cubic to monoclinic) match pymatgen's
  WulffShape to 10⁻⁸. References, atoms and scripts are in the repository
  (`crates/analysis/tests/bond_valence`, `crates/analysis/tests/wulff`,
  `tools/bond_valence_reference.py`, `tools/wulff_reference.py`); the tests do not need
  pymatgen.
- 489 tests (37 more than Phase 6a with the close buttons).

### Phase 6a: diffraction

The first of three parts of Phase 6 (analysis).

#### Powder diffraction
- A new crate, `mergen3d-analysis`, computes powder patterns of a crystal: X-rays from a Cu,
  Mo, Co, Fe, Cr or Ag anode (Kα1, and Kα2 at half intensity scaled by its own
  Lorentz–polarization factor) or at any wavelength, and neutrons at any wavelength.
- Reflections are enumerated in a sphere of reciprocal space, one half and its Friedel
  mates; structure factors sum the atoms with their occupancies and thermal factors
  (B = 8π²U from U_iso, B_iso or U_eq of U_aniso), in parallel. X-ray form factors follow
  from Doyle–Turner fits of the electron factors by the Mott–Bethe formula; neutron
  scattering lengths are Sears' (NIST). Elements without data are left out and named.
- Peaks gather the reflections of one 2θ; families gather those the space group's rotations
  (with the inversion of Laue symmetry) relate, each named by a representative hkl, with its
  multiplicity and |F|. Hexagonal axes give four indices (h k i l).
- Pseudo-Voigt peak shapes of a constant or Caglioti width and a Lorentzian fraction make
  the curve; measured patterns are read from xy, xye and csv files.

#### Electron diffraction
- Kinematic patterns of the zero-order Laue zone along a zone axis [u v w]: relativistic
  wavelength from the voltage, camera constant λL, spots out to a reach in Å⁻¹ with their
  intensities, the x axis along the nearest strong spot.

#### Plots
- One plot model draws on the screen and into SVG, PDF (a small writer of its own, base-14
  fonts) and PNG (an anti-aliased rasterizer with the Hack font) files, alike.

#### Diffraction panel
- A **Diffraction** tab in the bottom panel, opened by **Utilities → Powder Diffraction
  Pattern…** or **Electron Diffraction…**, with **Powder**, **Table** and **Electron**
  views. Patterns are computed in a background thread, one at a time, and again after an
  edit.
- Powder: beam, Kα2, 2θ range, thermal factors, peak shape; the curve, peaks, Bragg ticks
  and the hkl of the strongest peaks; zoom, pan, the nearest peak under the pointer, a click
  marks it; a measured pattern drawn over the calculated one.
- Table: every family's 2θ, d, hkl, multiplicity, |F| and intensity, with **Copy**.
- Electron: zone axis, voltage, camera length, reach; spots sized by intensity, the inner
  ones labelled where there is room, the spot under the pointer, wheel zoom.
- **Plot…** saves the view as SVG, PDF or PNG, drawn for paper; **Peaks CSV…**,
  **Curve CSV…** and **CSV…** (spots) save the tables.

#### Command line
- `--peaks`, `--pattern`, `--powder-plot`, `--spots` and `--saed-plot` write the files of
  the structure after the edits, in the window and with `--offscreen`; `--diffraction`,
  `--no-alpha2`, `--two-theta`, `--no-thermal`, `--fwhm`, `--caglioti`, `--eta`, `--step`,
  `--measured`, `--zone`, `--voltage`, `--camera-length` and `--g-max` set them up, and the
  panel in the window.

#### Close buttons
- The X of every window lights up under the pointer: a red square behind a white X, darker
  while pressed.
- The error window has an X as well as its OK button.
- The edit panel at the lower left of the 3D view has an X too; it leaves edit mode, as Tab
  and **Edit Data** do.
- Floating windows of dock tabs (a tab dragged out of the main window) have an X at the
  right end of their tab bar; it puts the tabs back in the main window, beside the tabs
  they open with, splitting off the bottom panel, the 3D view or the style panel again if
  every tab of it was dragged out.

#### Development
- The powder patterns match pymatgen 2026.10.24: 67 reference patterns of 31 structures
  (Si, NaCl, rutile, thermal factors, 26 COD structures of every crystal system) agree to
  10⁻⁵° and 10⁻⁶ of the intensities, 11,384 peaks. The references and the atoms they were
  made from are in the repository (`crates/analysis/tests/pymatgen`), with the script that
  makes them (`tools/diffraction_reference.py`); the tests do not need pymatgen.
- The scattering tables are generated from pymatgen's data files (MIT licence, cited in
  the source).
- 452 tests (34 more than the hardening round).

### v0.2 hardening

A short round between Phase 5 and Phase 6.

#### Command line
- `--offscreen` makes the command line's edits (`--slab`, `--adsorb`, `--supercell`,
  `--move`, …) as the window does and draws the edited structure, with the atoms the edits
  leave selected; `--save-structure` and `--new` work there too. The window and an
  offscreen run share one function per edit, which turns the structure and its selection into
  the edit.

#### Fixes found by trying the window by hand
- **File dialogs** on Windows list VASP's files without an extension (POSCAR, CONTCAR,
  CHGCAR, LOCPOT, …) next to `*.vasp`, and a name typed without an extension is saved as
  typed: CHGCAR stays CHGCAR, not CHGCAR.vasp.
- **Isosurfaces:** the level slider of a density without vacuum starts at its lowest value
  (0.02 e/Å³ in bulk silicon) instead of 10⁻⁴ of its highest, and the window keeps its width
  while the slider moves.
- **Volume rendering:** the logarithmic scale also starts no lower than the lowest value.
  Dragging a point of the transfer function moves the point pressed; a quick drag, or one
  started at a point's edge, added a new point instead.
- **2D map:** the profile line starts where the button was pressed; tick labels have the
  decimals of their step on the map and the profile (0.6, not 0.6000000000000001; 0.3, not
  0.3000); the "d Å" caption no longer touches the first tick; the map keeps its size while
  the first line is drawn, and the profile plot opens when the button is released.
- **Slices:** *Through 3 atoms* works when the three atoms are selected with their periodic
  images (from the Atoms list, for example), not only when exactly three spheres are.
- **Select › Element / Site / Wyckoff:** the status line counts spheres and atoms apart when
  periodic images are among them ("Selected 18 spheres (8 atoms)").
- **Select › Below Height:** a click in the height field no longer closes the menu, so a
  height can be typed; before, it could only be dragged.

#### Development
- A separate **Advisories** workflow checks the dependencies against the RustSec advisory
  database on every push and weekly; a new advisory shows red there without failing CI.
- serde_json 1.0.157 (RUSTSEC-2026-0649 and -0650).
- 418 tests (5 more than v0.2.0).

## v0.2.0 — Phases 4–5: volumetric data and a structure builder

The second release adds volumetric data (Phase 4: isosurfaces, slices and 2D maps, volume
arithmetic, sphere integrals, volume rendering) and a structure builder (Phase 5: editing,
cell operations and doping, surfaces). The phases are listed newest first.

### Phase 5c: surfaces

The last of three parts of Phase 5: slabs, interfaces and adsorption.

#### Slab
- A **Slab** tab in the Transform window cuts the crystal along any plane (h k l), or
  (h k i l) for hexagonal cells, from an oriented unit cell whose a′ and b′ lie in the plane
  (found with integer arithmetic, so high-index planes work). The window gives the
  interplanar spacing, the atoms per layer and the surface cell a′ b′ γ′.
- Atoms within 0.1 Å along the normal form a plane; each cut that gives a different
  sequence of planes is a termination, listed by its top and bottom planes ("O | O2Ti2") and
  marked when the two faces match. A new plane starts on the first matching termination.
- Thickness in layers or at least some Å; vacuum above; the slab centred or at the bottom
  of the cell; **Same faces** trims planes off the top until it matches the bottom; a′ × b′
  copies; the bottom N layers fixed for selective dynamics.
- Before anything changes the window gives the atoms, layers, planes, thickness, vacuum,
  area and the two faces, and warns when the slab is not stoichiometric or has a dipole
  across it (from the sites' oxidation states). The slab is P1 with c along the normal and
  a′ along x; its atoms stay grouped by their sites and per-atom columns come along. A
  1,000,000-atom slab is cut in about 14 ms.

#### Interface
- An **Interface** tab stacks the crystal of another tab (the film) on the open one (the
  substrate), both by their a–b faces. Matching supercells (Zur–McGill) are searched up to a
  largest area within length and angle tolerances in 1–2 ms; the table lists atoms, area,
  the strain of a′ and b′, the change of angle, the film's twist and the cell counts,
  smallest first. Supercells of a match already listed are left out, so hBN on graphene
  lists 1 : 1 once rather than also as 4 : 4, 9 : 9 and so on.
- The chosen match outlines the substrate cell in the 3D view. The strain goes to the film,
  the substrate or both (meeting halfway); the gap and the vacuum are set in Å. The result
  is one P1 structure: substrate, gap, film, vacuum.

#### Adsorption
- An **Adsorb** edit tool marks the sites of a slab's top face: top, bridge, fcc and hcp
  hollows (an atom of the next layer under the triangle makes it hcp) and four-fold hollows,
  from a periodic Delaunay triangulation of the surface atoms. Sites with the same
  surroundings form a class, one color each ("bridge O–Ti (2) ×24"); 960 surface atoms are
  classified in about 15 ms.
- Hovering a mark names its class; a click puts the molecule there, upright and raised by
  covalent radii (or at a set height), turned about the normal if asked, and leaves it
  selected for the gizmo. 26 ready molecules (H, O, N, C, OH, H₂O, O₂, H₂, N₂, CO, CO₂, NO,
  NH₃, NH₂, NH, CH₄, CH₃, CH₂, CH, CH₃OH, OCH₃, OOH, COOH, CHO, HCOO, C₂H₄) or a molecule
  open in another tab, bound through an atom chosen there.
- Placed atoms are marked in a per-atom `adsorbate` column, saved with the structure, and the
  site search leaves them out: the sites stay those of the bare surface as molecules are
  added.
- **Select → Below Height** selects the atoms lower than a height along the slab normal, so
  the bottom of a slab can be fixed.

#### Transform window
- Five tabs: Cell, Strain, Doping, Slab and Interface.
- **Reduce** previews the standard cell as a box where it will lie, with the space group and
  the atom count. Standard cells now keep site labels, per-atom columns and anisotropic
  displacements: each new atom is traced back to the atom it comes from.
- After **Apply** the fields go back to no change (1 × 1 × 1 copies, the identity matrix,
  no strain), so a second Apply does not repeat the edit.

#### Fixes
- Supercells and other new cells turn anisotropic displacement parameters (U11…U23, given
  in the cell's axes) into the new cell instead of copying them unchanged.
- A window opened with command-line edits frames the edited structure, and `--zoom`,
  `--along` and `--normal` apply to it (a slab's `--normal 0,0,1` looks down on its face).

#### Command line
- `--slab HKL` with `--layers`, `--thickness`, `--termination`, `--same-faces`,
  `--at-bottom`, `--fix-bottom` and `--vacuum`; prints the terminations and the slab.
- `--interface FILM` with `--interface-match`, `--interface-gap`,
  `--interface-strain film|substrate|both`, `--max-area` and `--match-tolerance`; prints the
  matches.
- `--adsorb MOL[@SITE[:N]]` (a ready molecule or a structure file) with `--adsorb-height`
  and `--adsorb-turn`; prints the site classes.
- `--select-below HEIGHT`.
- `--offscreen` warns that it draws the file as read when edits are given.

#### Development
- 413 tests (32 more than Phase 5b), with ignored timing tests for the slab, the site
  search and the lattice match.

### Phase 5b: cell operations and doping

The second of three parts of Phase 5.

#### Transform window
- **Edit → Transform…** (`--show transform`) has three tabs: Cell, Strain and Doping. Each
  operation is an undoable edit, or opens its result in a new tab named after it. A dashed
  box with a′ b′ c′ labels previews the new cell in the 3D view, and the window gives its
  parameters, volume and atom count before anything changes.

#### Cell
- Supercells (copies along a, b, c) and any transformation matrix, its rows the new vectors
  in terms of a, b, c, with fractions (`1/2`) and an origin shift; presets for √2×√2 R45°,
  the orthohexagonal cell and F → P and I → P. Copies a fractional matrix lands on one
  another merge; a matrix the structure does not repeat with is refused. Results are P1
  with the atoms still grouped by their sites. Up to 10 million atoms: a 1,026,895-atom
  supercell is built in 35 ms.
- **Reduce:** the Niggli-reduced cell (P1), and the standard conventional or primitive cell
  (from moyo), which keep the space group found with its sites.

#### Strain
- Percentages along a, b and c (angles kept), or a strain tensor in Voigt order (percent),
  with the change of volume shown. Atoms keep their fractional coordinates; the space group
  stays if all its operations still fit the cell, otherwise the crystal becomes P1. A
  volumetric grid follows the strained cell (but not a supercell or a new basis, whose atoms
  stay where they are).

#### Doping
- Choose among the selected atoms, all atoms of an element, or a site; a count or a
  percentage; substitute an element picked from the periodic table, or make vacancies.
  **Random** is reproducible from its seed; **Spread** picks each next atom farthest from
  those already chosen, across periodic boundaries (1,000 of 1,000,000 atoms in 0.22 s).
  **Preview** selects the atoms that would change and **Apply** changes the same ones.
  Substituted atoms form a new site.
- **Sort atoms by element** puts the atoms in one block per element (one POSCAR block each),
  dopants last.

#### Symmetry
- Wyckoff positions of supercells and other cells count atoms per standard cell: the sites of
  a rutile supercell show 2a and 4f, as in the unit cell.
- Supercells are searched quickly: their pure translations are found first (only translations
  the ones found do not already generate are checked) and moyo is given the primitive cell.
  A 32×32×3 rutile supercell (18,432 atoms) takes 10 ms instead of 4.6 s. Both ways give the
  same operations, orbits and Wyckoff positions.
- A cell that almost repeats, as a supercell with a few defects does, would take moyo
  seconds (2.9 s for one vacancy in 6,144 atoms). When its estimated cost is too high it is
  not searched, and the Symmetry panel says so.

#### Command line
- `--supercell` is an edit when a file is open or a structure is new; `--transform` (with
  `--origin`), `--reduce niggli|primitive|conventional`, `--strain`, `--strain-tensor`,
  `--substitute FROM:TO:N` (or `N%`; FROM is an element, a site or `selection`),
  `--vacancy FROM:N`, `--spread`, `--seed` and `--sort-atoms`.

#### Development
- 381 tests (27 more than Phase 5a).

### Phase 5a: editing

The first of three parts of Phase 5: the editing foundation.

#### Edit mode
- **EDIT DATA** in the toolbar, or `Tab`, enters edit mode: the tool strip offers Select,
  Move, Turn and Add, a gizmo (axis arrows, a free square, rings) sits on the selection,
  and a panel takes exact shifts (Å or fractions of a, b, c), angles and new atoms.
- Blender-style keys: `G` moves, `R` turns, `X` `Y` `Z` or `A` `B` `C` lock an axis, typed
  digits give the value, `Ctrl` snaps to 0.1 Å, 1/24 of a lattice vector or 5°, `Enter` or
  a click applies, `Esc` or a right click cancels.
- While dragging, only atom positions change on the GPU (the whole scene is rebuilt live
  for structures up to 5,000 atoms); bonds, polyhedra and symmetry follow on release.
- `X` or `Delete` deletes, `Shift+D` duplicates and starts moving the copies, `E` changes
  the element from a periodic table; the Add tool bonds a new atom to the atom clicked,
  pointing away from all its neighbours (across the cell's faces too), or places one in the
  plane through the selection.
- **Keep symmetry** (on by default): an edit changes a site of the asymmetric unit and its
  equivalent atoms follow, a site moved off a special position grows into more atoms; off,
  the crystal is reduced to P1 and atoms change one by one.
- Undo and redo for every edit (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`, and in the Edit menu
  and toolbar with the edit's name), 200 steps per tab within 1 GiB.

#### Structure data and new structures
- **Edit → Edit Data…** opens Structure Data: cell parameters (atoms keep their fractional
  or Cartesian positions), the space group by number or Hermann–Mauguin symbol (atoms made
  again from the sites) or **Reduce to P1**, and the site table (label, element, x, y, z,
  occupancy, U_iso; atoms for molecules) edited row by row. Values that do not fit the
  crystal system of the group are pointed out.
- **File → New Structure…** (`Ctrl+N`) starts an empty crystal (cell and space group) or
  molecule in a new tab, in edit mode.
- A volumetric grid that spans the cell stretches with a new cell.

#### Selective dynamics
- The panel's *Fix* row fixes the selected atoms along any of x, y, z, or frees them. Fixed
  atoms are marked in the 3D view, the Atoms table gains a *Fixed* column, and POSCAR
  files write the flags.

#### Projects
- Edited and new structures are saved in the project as a native record (JSON, every
  number read back exactly): atoms, sites, symmetry operations and per-atom columns, with
  the box of a volumetric grid that followed a new cell. Unedited structures still travel
  as their source files. Project version 4; older projects open as before.

#### Command line
- `--edit`; edits of the atoms `--select` picks: `--move`, `--turn`, `--element`,
  `--delete`, `--fix`; `--add`, `--cell`, `--space-group`, `--no-symmetry`,
  `--new crystal|molecule` and `--save-structure`. `--show data` and `--show new` open
  the windows.

#### Fixes and speed
- CIF files no longer write `-0.000000` for coordinates an edit left a hair below zero, and
  the hover card, the Output panel, the Atoms table and Structure Data no longer show `-0.00000`.
- The display model of a scene is built faster: bonds already in order are used as they
  are, boundary images and the bond graph are built side by side, neighbour completion
  runs in parallel, and pair statistics and polyhedra ligands are found alongside the
  display. Showing an edited 1,026,895-atom structure takes 0.33 s (0.50 s before); while
  1,000 of its atoms are dragged, a frame takes about 7 ms.

#### Development
- 354 tests (36 more than Phase 4).

### Phase 4: volumetric data

Phases 4a (formats and isosurfaces), 4b (slices and 2D maps) and 4c (volume arithmetic,
sphere integrals, volume rendering).

#### Files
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

#### Isosurfaces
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

#### Slices and 2D maps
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

#### Volume arithmetic
- **Utilities → Volume Arithmetic** makes a field from a formula over letters A, B, C…, each
  a field of the open data or of another file over the same box: numbers, + − × ÷ ^,
  parentheses, abs, sqrt, exp, log, log10, min and max, as in `A - B - C` for the charge a
  bond moves. Files on another grid over the same box are interpolated trilinearly; other
  boxes are refused.
- The result is a new field of the open data in the same tab, for isosurfaces, slices,
  volume rendering and **Save Volumetric Data As**; later formulas can use it. Formulas are
  evaluated in parallel in double precision: 300³ points in 28 ms.
- Projects keep each formula with its operands' files, byte for byte, and make the field
  again on opening.

#### Sphere integrals
- **Utilities → Sphere Integrals** sums every field over spheres around the atoms of the
  cell (a radius per element, covalent radii to start with), the selected atoms, or a point
  in fractional coordinates.
- Grid points count by their share of the volume; points the sphere's surface cuts count
  in part, through 4×4×4 sub-samples on coarse grids or by how far the surface cuts their
  cell. Spheres wrap around periodic cells; non-periodic grids use trapezoid weights.
- The table gives electrons, μB or eV·Å³ per sphere, spin up and spin down for
  spin-polarized data, and the sums over the spheres and the cell; **Copy** copies it as
  tab-separated text. Five spheres over a spin-polarized 300³ grid take 60–75 ms.

#### Volume rendering
- **Objects → Volume Rendering** draws a field as a glowing cloud: rays marched through the
  grid on the GPU, unlit emission and absorption, stopping at atoms and other opaque
  surfaces, blended with translucent surfaces without sorting.
- A transfer function editor: a color scale over a linear or logarithmic range and an
  opacity curve of draggable points over a histogram of the values, with ramp, valley,
  band and flat shapes; **Fit** picks them from the values (a logarithmic ramp for
  densities spanning decades, a symmetric valley for signed data).
- The grid is stored on the GPU as 16-bit floats and sampled trilinearly; steps start at a
  per-frame offset that temporal anti-aliasing averages away. A 300³ grid uploads in
  41 ms and renders over 2×2×2 cells at 1600x900 in 5.2 ms a frame.
- Viridis joins the color scales of isosurfaces, slices and volume rendering.
- Projects keep the volume rendering settings, and the Integrals window's spheres and radii.
- Command-line options: `--formula`, `--operand`, `--integrate`, `--radii`, `--volume`,
  `--volume-field`, `--volume-range`, `--volume-log`, `--volume-linear`, `--volume-colors`,
  `--volume-opacity`, `--volume-density`; `--show arithmetic`, `--show integrals` and
  `--show volume` open the windows.

#### Development
- 318 tests (60 more than v0.1), with GPU tests that compare the GPU surfaces with the CPU
  reference and check tiling, cutting, blending and colors, slice colors, contours and
  translucency, and how volume rendering absorbs, maps colors and stops at surfaces. Benchmarks for large grids run with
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
