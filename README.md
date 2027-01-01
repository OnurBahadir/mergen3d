# MERGEN3D

[![CI](https://github.com/OnurBahadir/mergen3d/actions/workflows/ci.yml/badge.svg)](https://github.com/OnurBahadir/mergen3d/actions/workflows/ci.yml)

**Molecular & Electronic Rendering Graphics Engine**: a fast 3D program for crystal
structures, molecules, volumetric data (electron/nuclear densities, orbitals) and crystal
morphologies. Written in Rust on wgpu and egui. 

> **Status: v0.4 is the latest release, with a ready-made Windows program
> ([Download](#download)). It adds the analysis of molecular-dynamics runs (Phase 7e);
> v0.3 brought Phases 6, 7 and 9. New since v0.4, not released yet: a command
> palette, shortcuts of your own and preferences (Phase 10a), and the files of VASP,
> Quantum ESPRESSO, CASTEP, FHI-aims, Gaussian and ORCA (Phase 8).** MERGEN3D
> opens and saves CIF, POSCAR, XYZ/extended XYZ, PDB, MOL/SDF, CHGCAR/LOCPOT/ELFCAR, cube,
> XSF and LAMMPS data files, detects the space group and Wyckoff positions, and draws structures with bonds, the unit cell, periodic images and
> partial occupancies, in realistic, classic, toon or pastel lighting, at over 60 FPS with a
> million atoms. It adds coordination polyhedra, displacement ellipsoids, lattice planes,
> hydrogen bonds, vectors on atoms (forces, magnetic moments), and distance, angle and
> dihedral measurements; transparent surfaces blend without sorting. Atoms can be picked,
> selected (also by lasso, element, site, Wyckoff position or symmetry equivalence), hidden
> and labelled. An Atoms table lists millions of atoms, and Summary and Symmetry panels
> describe the structure. Volumetric data draws as isosurfaces computed on the GPU, with
> several levels, positive and negative lobes, periodic tiling and colors from another
> field or file, and as slices: colored, contoured planes in the scene, each also open as a
> 2D map with a value readout, line profiles and image or text export. Formulas make new
> fields from the data and from other files (`A - B - C`), spheres around atoms sum the
> charge and the moment, and volume rendering draws a field as a glowing cloud through an
> editable transfer function. In edit mode, atoms are moved and turned with a gizmo or
> Blender-style keys, added, deleted, duplicated and changed to another element, with their
> symmetry-equivalent atoms following; the cell, space group and sites are edited as numbers,
> structures are started from scratch, atoms are fixed for selective dynamics, and every
> change can be undone. Cells are transformed (supercells, any matrix, the Niggli-reduced
> and standard cells) and strained, and atoms are substituted or removed, at random or
> spread apart. Slabs are cut along any (h k l) with a chosen termination, vacuum and fixed
> bottom layers, two slabs are stacked into an interface over a lattice match, and
> molecules are placed on the top, bridge and hollow sites of a surface. A Diffraction panel
> computes powder X-ray and neutron patterns and electron diffraction patterns, matching
> pymatgen's, draws a measured pattern over them, and saves plots as SVG, PDF or PNG and
> tables as CSV. An Analysis panel lists each site's neighbours, bond-valence sum, oxidation
> state and polyhedron distortion, plots partial and total radial distributions, and draws
> the Wulff shape of a crystal from the surface energies of its faces; for a
> molecular-dynamics run it plots energy, temperature, distances and bond lengths against
> time, the mean squared displacement with diffusion coefficients, and the radial
> distribution averaged over the run. Trajectories (VASP
> XDATCAR, LAMMPS dumps, multi-frame XYZ, ASE `.traj`, NEB folders) stream from disk and
> play under the 3D view, a million atoms included, with atoms followed out of the cell,
> trails behind them and each frame's energy; they save again as XDATCAR, extended XYZ,
> LAMMPS dumps or ASE trajectories. A trajectory, a turntable
> or a camera moving smoothly between kept views exports as an AV1 MP4, a GIF or numbered
> PNG images. Vibrational modes from phonopy's band, mesh and q-point files move in the
> supercell their wave vector needs, with arrows along the displacements, exactly as
> phonopy's own modulations. The outputs of VASP, Quantum ESPRESSO, CASTEP, FHI-aims,
> Gaussian and ORCA open at their last structure, with every step's energy, forces,
> pressure and moment in a table and a plot, and their vibrational modes; their input files
> open too and are written back with everything but the structure kept. A path tracer of its
> own renders the scene on the GPU with soft
light from a studio, a sky or an HDR photograph, matte, glossy, metal and glass materials,
depth of field and a denoiser, in the 3D view as samples add up and as images up to 16K.
Structures open in tabs, phases can be drawn over one another, a
> tab saves as one `.mergen` project file, and images export at up to 16K, or as SVG and PDF
> with the scene as shapes and text. A command palette (`Ctrl+K`) finds and runs every
> command, every shortcut can be changed, and the window remembers its place, its panels and
> the files opened. Without a file
> the window starts empty; `--demo` shows a generated SrTiO3 supercell. See
> [Roadmap](#roadmap) and [PLAN.md](PLAN.md) for what comes next and
> [CHANGELOG.md](CHANGELOG.md) for what each release brought.

![MERGEN3D window: a SrTiO3 supercell with the Ti atoms selected and labelled](docs/images/window.png)

The interface has its own look, "Instrument": graphite panels with hairline borders, a cyan
accent, and Å rulers, readouts and an axis compass around the 3D view. The panels dock and
can be dragged around. Controls for features that are not built yet are shown greyed out;
their tooltips name the phase that brings them.

## Download

**Windows (64-bit, Windows 10 or 11):** download `mergen3d-0.4.0-windows-x64.zip` from the
[release page](https://github.com/OnurBahadir/mergen3d/releases/latest), unzip it anywhere
and run `mergen3d.exe`. Nothing is installed and nothing else is needed but a GPU with
DirectX 12 or Vulkan.

- `mergen3d.exe` opens the window, without a console; drop files on it or use *Open With*.
- `mergen3d-cli.exe` is the same program with a console, for the command line below
  (`mergen3d-cli --help`, `--offscreen`, `--video`, `--benchmark`): the examples that say
  `mergen3d` work with `mergen3d-cli`.
- The program is not signed, so the first time Windows says *Windows protected your PC*:
  click **More info**, then **Run anyway**. To check the download first, compare its
  SHA-256 with the `.sha256` file next to the zip on the release page:

  ```powershell
  Get-FileHash .\mergen3d-0.4.0-windows-x64.zip -Algorithm SHA256
  ```

**Linux and macOS:** no ready-made program yet; build it from source as below.

## Build and run

Requires Rust 1.100+ and a GPU with Vulkan, DirectX 12 or Metal.

```sh
cargo run --release -p mergen3d                    # an empty window: Ctrl+O opens a file
cargo run --release -p mergen3d -- quartz.cif      # open a file
cargo run --release -p mergen3d -- --demo          # 12x12x12 SrTiO3 demo (8,640 atoms)
cargo run --release -p mergen3d -- --supercell 59  # the demo with 1,026,895 atoms
cargo run --release -p mergen3d -- --supercell 2x4x3  # 2 x 4 x 3 cells along a, b, c
cargo run --release -p mergen3d -- XDATCAR --play  # play a trajectory
```

The window starts with an empty "No structure" tab; the first file opened (Ctrl+O) or
structure made (Ctrl+N) takes its place. The demo is a generated SrTiO3 supercell for
benchmarks and tests: `--demo` opens it, and so does `--supercell` without a file. The
**Demo supercell** section of the left panel shows it (*Show demo*) or rebuilds it with its
own count along each axis; tick **a = b = c** to change all three together.

`mergen3d --help` lists every option. Among them: `--lighting realistic|classic|stylized`,
`--style ball|space|wire|stick`, `--boundary -1:2`, `--colors jmol|rasmol`,
`--select Ti1 --labels selected`, `--background ffffff` and `--zoom 1.5`. Phase 3a adds
`--style poly`, `--plane 1,1,1:1.5`, `--hbonds`, `--ellipsoids 50`, `--vectors moments`,
`--measure 3,0,5` (sphere indices), `--along 1,1,0` and `--normal 1,1,1`. Phase 3b adds
several files at once (each in a tab), `--tab atoms`, `--filter 'O z>0.5'`,
`--phase water.xyz@0.5,0.5,1:space`, `--save-project out.mergen`, `--show phase` and
`--image out.png --image-size 7680x4320` (with `--offscreen`). Phase 4a adds
`--isosurface 0.05,0.2`, `--iso-field up`, `--iso-opacity 0.8`, `--no-isosurfaces`,
`--color-by LOCPOT` (or a field such as `magnetization`), `--color-scale spectrum` and
`--color-range -2:2`. Phase 4b adds `--slice 1,1,0:0.5` (a plane and how far out, in
spacings), `--slice-atoms 1,2,5`, `--slice-field up`, `--slice-scale heat`,
`--slice-range 0.01:3`, `--slice-log` or `--slice-linear`, `--contours 12`,
`--slice-opacity 0.7` and `--map-image map.png` (the first slice's 2D map). Phase 4c adds
`--formula diff=A-B-C` with `--operand B=slab/CHGCAR` (a letter for a field of another
file, or `B=.:magnetization` for one of the open data), `--integrate cell` or
`--integrate 0.5,0.5,0.5:1.2` (a point and a radius), `--radii Ti=1.4,O=0.8`, `--volume`,
`--volume-field up`, `--volume-range 0.01:10`, `--volume-log` or `--volume-linear`,
`--volume-colors viridis`, `--volume-opacity band` and `--volume-density 0.7`. Phase 5a adds
`--edit`, edits of the atoms `--select` picks (`--move 0,0,0.5`, `--turn 90:z`,
`--element N`, `--delete`, `--fix z`), `--add O@0.5,0.5,0`, `--cell 5.64,5.64,5.64,90,90,90`,
`--space-group Fm-3m`, `--no-symmetry`, `--new crystal` (or `molecule`) and
`--save-structure out.vasp`. Phase 5b makes `--supercell 2x2x1` an edit when a file is open
and adds `--transform 1,-1,0/1,1,0/0,0,1` (fractions such as `1/2` allowed) with
`--origin 0.5,0,0`, `--reduce niggli` (or `primitive`, `conventional`),
`--strain 1,1,-0.5` (percent along a, b, c), `--strain-tensor 1,0,0,0,0,0.5`,
`--substitute Ti:Nb:2` (or `Ti:Nb:5%`, a site label, or `selection`), `--vacancy O:1`,
`--spread`, `--seed 7` and `--sort-atoms`. Phase 5c adds `--slab 110` (or `1,1,0`, or
`h,k,i,l`) with `--layers 4` or `--thickness 12`, `--termination 2`, `--same-faces`,
`--at-bottom`, `--fix-bottom 2` and `--vacuum 15`; `--interface film.cif` with
`--interface-match 1`, `--interface-gap 2.5`, `--interface-strain film|substrate|both`,
`--max-area 400` and `--match-tolerance 3`; `--adsorb CO@top:3` (a molecule, a kind of site
and the number of its class) with `--adsorb-height 2` and `--adsorb-turn 45`; and
`--select-below 5`. These runs print the terminations, matches and site classes they choose
from. Phase 6a adds diffraction files of the structure after the edits: `--peaks peaks.csv`,
`--pattern pattern.csv` and `--powder-plot powder.svg` (or `.pdf`, `.png`) for the powder
pattern, set by `--diffraction mo` (an anode, or `xray:0.7093`, `neutron:1.54`),
`--no-alpha2`, `--two-theta 10:120`, `--no-thermal`, `--fwhm 0.05` or
`--caglioti 0.004,-0.002,0.004`, `--eta 0.3`, `--step 0.02` and `--measured scan.xy`; and
`--spots spots.csv` and `--saed-plot saed.png` for the electron pattern, set by
`--zone 1,1,0`, `--voltage 300`, `--camera-length 800` and `--g-max 2`. Phase 6b adds
`--sites sites.csv` (with `--gga` for GGA-relaxed structures); `--rdf rdf.csv` and
`--rdf-plot rdf.svg`, set by `--rdf-max 8`, `--rdf-step 0.01`, `--rdf-sigma 0.05`,
`--rdf-pairs Ti-O,O-O` and `--rdf-n`; and `--wulff-plot shape.png` and
`--wulff-table shape.csv` for the crystal shape of `--wulff 1,0,0,1.2/1,1,1,0.9` (or a file
of `h k l energy` lines) in `--wulff-unit j` or `ev`. In the window these options also set
up the Diffraction and Analysis panels. Phase 7a adds, for a trajectory, `--frame 120`
(from 1), `--play`, `--fps 24`, `--repeat loop|once|bounce`, `--between 3` (steps drawn
between frames), `--dt 2` (fs per step), `--unwrap`, `--keep-bonds`, `--trail 30` (frames
of trails behind the selected atoms) and `--lammps-types 1=Sr,2=Ti,3=O`. Phase 7b adds
`--video run.mp4` (or `.gif`, or `.png` for numbered frames; with `--offscreen`),
`--video-codec h264` (through ffmpeg), `--video-size 1920x1080`, `--video-fps 30`,
`--video-quality 70`, `--video-length 120` (frames without a trajectory),
`--frames 10:500:5` (first, last, every n-th), `--turntable 360`, `--time-label` and
`--save-trajectory out.extxyz`, which saves and exits without a window. Phase 7c adds, for
a phonopy file, `--mode 9:3` (q-point and band, from 1), `--mode-amplitude 0.5` (Å),
`--mode-phase 90` (degrees), `--mode-frames 30` and `--mode-supercell 2x1x1`; the mode
plays like a trajectory, so `--video` and `--save-trajectory` take it too. Phase 9a adds
`--render`, which path traces the 3D view in the window, or `--image` with `--offscreen`;
`--samples 256`, `--bounces 6`, `--environment studio|sky|gradient|sky.hdr`,
`--no-denoise`, `--aperture 0.5` (lens radius in Å) and `--focus 40` (Å from the eye).
Phase 9b adds `--lighting pastel` (and `toon`, the same as `stylized`), `--pastel 0.7` (how
far colors are lightened) and vector images: `--image scene.svg` or `scene.pdf` with
`--offscreen`. Phase 7d opens ASE trajectories (`md.traj`) and writes them with
`--save-trajectory run.traj`; `--dt` defaults to the time step of an ASE MD run, and
`--time-label` adds the frame's energy. Phase 7e analyses a molecular-dynamics run:
`--md run.csv` and `--md-plot run.svg` for energy, temperature, bond lengths and the
measurements of `--measure` against time; `--msd msd.csv` and `--msd-plot msd.svg` for the
mean squared displacement and diffusion coefficients, set by
`--msd-directions space|plane|normal` and `--msd-start every|first`; `--md-rdf rdf.csv` and
`--md-rdf-plot rdf.svg` for the radial distributions averaged over the run (with the
`--rdf` options above); all over the times of `--md-range 1:7` (ps). Phase 10a adds
`--settings FILE` and `--no-settings` (see [Preferences](#preferences)), and `--show` takes
`palette`, `preferences` and `shortcuts`. Phase 8 opens the output of DFT and
quantum-chemistry programs, where `--frame` picks a step (else the last) and `--mode 1:7` a
vibrational mode; `--steps steps.csv` and `--steps-plot steps.svg` save the steps' table and
plot, and `--save-structure` writes input files too (`.pwi`, `.cell`, `geometry.in`,
`.gjf`, `.inp`).
Edits apply alike in the window and with `--offscreen` (the same code makes them), so a
script can draw an edited structure without a window. `--along` and `--normal` refer to the
edited cell:

```sh
mergen3d --new crystal --cell 5.64,5.64,5.64,90,90,90 --space-group Fm-3m \
  --add Na@0,0,0 --add Cl@0.5,0.5,0.5 --save-structure NaCl.cif   # rock salt, 8 atoms
mergen3d NaCl.cif --reduce primitive --supercell 2x2x2 --substitute Na:K:25% --spread \
  --vacancy Cl:1 --sort-atoms --save-structure doped.vasp        # Na6 Cl7 K2
mergen3d rutile.cif --slab 110 --layers 4 --fix-bottom 2 --supercell 3x2x1 \
  --adsorb CO@top:3 --save-structure TiO2-110-CO.vasp            # 146 atoms, 72 fixed
mergen3d hBN.cif --interface graphene.cif --match-tolerance 0.5 \
  --save-structure hBN-graphene.vasp                            # 27 : 28 cells, -0.09 %
mergen3d calcite.cif --offscreen 64x64 --two-theta 20:70 \
  --peaks calcite.csv --powder-plot calcite.pdf                 # 20 peaks, Cu Kα1 + Kα2
mergen3d calcite.cif --offscreen 64x64 --sites sites.csv --rdf-max 6 \
  --rdf-plot rdf.png                                            # GII 0.27 v.u.
mergen3d Ni.cif --offscreen 64x64 --wulff 1,0,0,2.21/1,1,0,2.29/1,1,1,1.92 \
  --wulff-plot Ni.svg --wulff-table Ni.csv                      # 26 faces
mergen3d XDATCAR --offscreen 1280x720 --video run.mp4 --frames ::2 \
  --turntable 360 --time-label --dt 2                           # 100 frames, 4.2 MB
mergen3d dump.lammpstrj --lammps-types 1=Sr,2=Ti,3=O --frames 5:50:5 \
  --save-trajectory part.lammpstrj                              # 10 frames
mergen3d md.traj --frames ::10 --save-trajectory every10.traj  # ASE reads it back
mergen3d band.yaml --mode 9:3 --mode-amplitude 0.6 --offscreen 800x600 \
  --video mode.mp4 --time-label                                 # NaCl at X, 2x1x2 cells
mergen3d OUTCAR --offscreen 64x64 --steps steps.csv --steps-plot steps.svg \
  --save-structure relaxed.vasp                                 # the last step
mergen3d --demo --offscreen 1920x1080 --image cover.png --render --samples 256 \
  --environment sky                                             # 13.8 s
mergen3d --demo --supercell 2 --lighting pastel --background ffffff --labels all \
  --offscreen 1280x800 --dpi 96 --image figure.svg              # 431 shapes, 46 texts
```

On Windows, Smart App Control must be off; otherwise it blocks locally built programs.

### Files

Open files with **File → Open** (`Ctrl+O`), the **+** of the tab strip, by dropping them on
the window, or by naming them on the command line. Each file opens in a tab of its own, and
each structure of a CIF with several data blocks too (up to 16). **File → Save Structure As**
(`Ctrl+Shift+S`) writes the structure in the format its extension names; **File → Save
Volumetric Data As** writes the grid as a CHGCAR, cube or XSF file; **File → Save
Project** (`Ctrl+S`) saves the tab as a project (see [Projects](#projects)).

| Format | Extensions | Read | Write |
|---|---|---|---|
| CIF 1.1 (and CIF 2.0 syntax) | `.cif` `.mcif` | symmetry from the operation list, Hall or H-M symbol, or IT number; mixed sites; U/B; aniso | asymmetric unit with operations, else P1 |
| VASP POSCAR/CONTCAR | `.vasp` `.poscar`, `POSCAR*` `CONTCAR*` | VASP 4 and 5, selective dynamics, negative or per-axis scale | VASP 5, Direct |
| XYZ / extended XYZ | `.xyz` `.extxyz` | several frames; `Lattice`, `pbc`, `Properties` arrays, info keys | extended XYZ |
| PDB | `.pdb` `.ent` | `CRYST1`, `ATOM`/`HETATM` fields, `MODEL`s, `CONECT`, hybrid-36 serials | same |
| MDL Molfile / SD file | `.mol` `.sdf` `.sd` | V2000 and V3000, bonds, charges, SD data items | V2000 (V3000 over 999 atoms) |
| VASP volumetric data | `CHGCAR*` `CHG*` `PARCHG*` `AECCAR*` `LOCPOT*` `ELFCAR*` | the structure and its grids; spin (total, magnetization) and non-collinear (m_x, m_y, m_z) blocks; augmentation lines skipped | every field, Fortran number layout |
| Gaussian cube | `.cube` `.cub` | molecules or crystals, Bohr or Å, a field per orbital of an orbital list | one field |
| XCrySDen XSF | `.xsf` | crystals and molecules, 3D data grids | structure and every field |
| Quantum ESPRESSO input (`pw.x`) | `.in` `.pwi` `.pwin` `.qe` | every `ibrav`, `celldm` and `A`, `B`, `C`; all units of `ATOMIC_POSITIONS`; fixed atoms | structure; the rest of the file kept |
| CASTEP cell | `.cell` | `LATTICE_CART` and `LATTICE_ABC`, `POSITIONS_FRAC` and `POSITIONS_ABS`, units, `SPIN`, fixed atoms | same |
| FHI-aims geometry | `geometry.in`, `.next_step` | `atom` and `atom_frac`, `constrain_relaxation`, `initial_moment` | same |
| Gaussian input | `.gjf` `.com` | Cartesian atoms and Z-matrices with variables, `Tv` cell vectors, fixed atoms | same |
| ORCA input | `.inp` | `* xyz`, `* int` and `* gzmt` | same |
| LAMMPS data | `.data` `.lmp`, `data.*` | atom styles atomic, charge, full, molecular, bond, angle; triclinic boxes; elements from the `Masses` comments or masses | atom style atomic, with bonds when the structure has them |

Any of these may be compressed with gzip, xz, bzip2 or zstd (`quartz.cif.gz`); compression is
recognized on reading and applied on writing when the name ends in `.gz`, `.xz`, `.bz2` or
`.zst`. Files whose name says nothing are recognized by their content. Reader notes (skipped
rows, assumed values) go to the Log panel. Trajectories, phonopy's mode files and the output
of DFT and quantum-chemistry programs open the same way; see [Trajectories](#trajectories),
[Vibrational modes](#vibrational-modes) and
[DFT and quantum-chemistry files](#dft-and-quantum-chemistry-files).

### Display

- **Styles:** ball & stick, space filling, wireframe and stick (keys `1` `2` `4` `5`).
  Sites with partial occupancy are drawn as pie-sliced spheres.
- **Lighting** (Style panel, or **Properties → General**):
  - *Realistic*: physically based light from a generated studio environment, ambient
    occlusion, soft shadows, AgX tone mapping.
  - *Classic*: Phong shading without shadows.
  - *Stylized*, in two looks picked under it: *Toon*, banded shading with black contour
    lines, and *Pastel*, flat colors lightened toward white (the *Pastel* slider sets how
    far) with lines in a darker shade of each color, no shadows.

  Ambient occlusion, shadows, outlines, exposure, line width and temporal anti-aliasing
  can be adjusted. Still views keep refining for 32 frames.
- **Properties → Atoms:** radius scale, color scheme (Jmol or RasMol CPK), and the color
  and radius of each element. **Properties → Bonds:** bond radius.
- **Boundary** (Style panel or **Objects → Boundary**): the range of fractional coordinates
  drawn, and what is added beyond it: nothing, bonded neighbours, or whole molecules.
- **Bonds** (the *Bonds* row of the Objects table, or **Edit → Bonds**): for every element
  pair of the structure, whether it bonds and over which distances, where the rule comes
  from, and how many bonds were found at which lengths. Default rules: a pair table (bond
  lengths after Allen et al. 1987; metal–oxygen ranges from bond-valence parameters of Brese
  & O'Keeffe 1991), else covalent radii r₁ + r₂ + 0.4 Å, with no metal–metal bonds when
  anions are present. Bonds a file lists (MOL/SDF, PDB `CONECT`) are used as they are.
- **Labels:** off, on the selected atoms, or on all atoms (up to 20,000).
- **Polyhedra** (*Polyhedral* style, key `3`, or **Objects → Polyhedra**): convex hulls of
  the ligands bonded to each center, translucent, with their true face edges. Centers are
  switched on per element; by default cations bonded to anions. The hover card gives the
  coordination, shape, volume, mean bond length, distortion index (Baur 1974) and quadratic
  elongation (Robinson et al. 1971).
- **Displacement ellipsoids** (**Properties → Atoms**): ORTEP-style ellipsoids from the
  file's anisotropic U or B, turned by the symmetry operation of each copy, at a chosen
  probability (50 % by default); isotropic atoms are spheres of their U_iso.
- **Lattice planes** (**Objects → Lattice Planes**): any number of (h k l) planes cut to
  the boundary, each at its own spacing, color and opacity, with d listed.
- **Hydrogen bonds** (**Edit → Bonds**): D–H···A with D, A ∈ {N, O, F}, H···A ≤ 2.5 Å and an
  angle of at least 120°, drawn as dashed lines.
- **Vectors** (**Objects → Vectors**): arrows on atoms from any three-component column
  (`forces` of extended XYZ, magnetic moments of `.mcif` files) or set by hand on the
  selected atoms, in Cartesian or crystal-axis components. Moments follow the magnetic
  operations, time reversal included, and sit centered on their atom. Length, radius,
  color and anchor can be set; the hover card gives the components and length.
- **Measurements** (tools `D` `A` `E`, **Objects → Measurements**): distances, angles and
  dihedral angles stay in the scene as dashed lines with their values, are listed,
  copied and removed in their window, and follow their atoms when the boundary changes.
- **Transparency:** polyhedra and planes are blended order-independently (weighted
  blended OIT, McGuire & Bavoil 2013) before anti-aliasing; clicks reach the atoms behind
  them.
- **Orientation** (**Objects → Orientation**): look along a lattice direction [u v w] or onto
  a plane (h k l).

### Volumetric data

A CHGCAR, LOCPOT, ELFCAR, cube or XSF file opens with its grid, and isosurfaces show at a
level picked from the values. **Objects → Isosurfaces** (the *Isosurfaces* row of the Objects
table, or **Levels…** next to the *Isosurfaces* check of the Style panel) sets them up:

- **Data:** what the grid holds (charge density in e/Å³, potential in eV, ELF, orbital), its
  size, and the field drawn: the file's fields, and for spin-polarized CHGCARs also spin up
  and spin down, made from the total and the magnetization.
- **Levels:** any number, each with its color, opacity and visibility. For signed data
  (orbitals, magnetizations) a level draws a positive and a negative lobe, at +level and
  −level, in two colors. Sliders run on a logarithmic scale for densities.
- **Colors:** each level's own colors, or colors from a field of the same file or of
  another file over the same box (**Other file…**, such as a LOCPOT over a CHGCAR), through
  a blue–white–red, spectrum, heat, gray or Viridis scale. The range starts at the values seen on
  the surfaces; **Fit** finds them again after the levels change.
- **Fill the boundary:** when the grid spans the unit cell, the surfaces repeat over the
  boundary and are cut at its faces, like the atoms.

Surfaces are computed on the GPU with marching cubes whenever a setting changes (12 ms for
a 256³ grid). Translucent surfaces blend with polyhedra and planes without sorting; opaque
ones receive ambient occlusion and shadows. A grid too large for the GPU is stored there as
16-bit floats, and if still too large, every second (third…) point; the program keeps every
value, and the status bar's *Grid* cell says how the GPU holds it (`300×300×300 F32`).

![Isosurfaces of a synthetic SrTiO3 charge density colored by its magnetization, with the Isosurfaces window](docs/images/window-isosurfaces.png)

### Slices and 2D maps

**Objects → Slices** (or the *Slices* row of the Objects table) cuts the volumetric data
with planes:

- **Planes:** a lattice plane (h k l) at a distance from the origin, in spacings d (the
  *At* slider runs over the boundary), or the plane through three selected atoms. A plane
  is cut at the boundary box, or at the grid's box for molecules, and drawn in the scene,
  unlit, so its colors read like the map's.
- **Colors:** any field of the file (spin up and down too), through the blue–white–red,
  spectrum, heat, gray or Viridis scale, on a linear or logarithmic range. **Fit** picks a scale
  and range from the values on the slice: symmetric blue–white–red for signed data, a
  logarithmic heat scale for densities that span decades.
- **Contours:** any number of lines, evenly spaced in the scale between the range's ends,
  in a color and opacity of their own. They keep their width in pixels at any zoom.
- **Opacity:** translucent slices blend with isosurfaces, polyhedra and planes without
  sorting; atoms behind them can still be clicked.

The **2D MAP** tab of the bottom panel shows one slice flat, with Å axes, a color bar with
its contour levels, and the outline of the polygon. The wheel zooms, the right (or middle)
button pans, a double click resets. Hovering reads out the position (in the plane and in
fractional coordinates) and the value interpolated from the grid there. Dragging with the
left button draws a line profile, plotted under the map and copied with **Copy profile**;
a right click clears it. **PNG…** writes the map as an image, enlarged to about 1600 pixels
on its longer side (at most eight times), **Data…** the sampled values as a text matrix.

The slice is sampled once, in parallel, at three quarters of the finest grid step (up to
2048 samples a side), and only again when its plane, field or boundary changes; colors,
range and contours change on the GPU. Three slices through 2×2×2 cells of a 300³ grid
(2.66 million samples) take 42 ms.

![A (1 1 0) slice through a silicon charge density with the Slices window and the 2D map](docs/images/window-slices.png)

### Volume arithmetic

**Utilities → Volume Arithmetic** makes new fields from a formula. Its operands are letters,
each standing for a field of the open data or of another file over the same box (**Open
file…**): with the CHGCARs of a surface with a molecule on it, of the bare surface and of
the molecule alone, `A - B - C` is the charge the bond moves. A formula takes numbers, the
operators `+ - * / ^` (or − × ÷), parentheses, abs, sqrt, exp, log, log10, min and max. A
file on another grid over the same box is interpolated onto the open data's grid; one over
another box is refused. The result joins the open data as a new field, in the same tab: isosurfaces,
slices and volume rendering draw it, **File → Save Volumetric Data As** writes it, and
**Edit** loads its formula again to change it. A project keeps the formula and the files of
its operands, byte for byte, and makes the field again on opening. Formulas are evaluated
in parallel, in double precision: 300³ points in 28 ms.

![The Volume Arithmetic window making diff = A − B from the total density and the magnetization of a spin-polarized CHGCAR](docs/images/window-arithmetic.png)

### Sphere integrals

**Utilities → Sphere Integrals** sums every field of the data over spheres: one around each
atom of the cell, with a radius per element (covalent radii to start with), around the
selected atoms (images beyond the cell too), or around a point in fractional coordinates of
the grid's box. Each grid point stands for its share of the box's volume, with trapezoid
weights at the faces of a non-periodic grid; spheres wrap around periodic cells. Points
near the sphere's surface count in part: through 4×4×4 sub-samples where the grid is
coarse for the sphere, else by how far the surface cuts their cell.

The table gives each sphere's position, radius, integral per field and volume, and the
sums over the spheres and over the whole cell or box: electrons for densities, μB for
magnetizations, eV·Å³ for potentials. Spin-polarized data adds spin up and spin down, so
each atom's moment and its channels read side by side. **Copy** copies the table as
tab-separated text; `--integrate` with `--offscreen` prints it. Five spheres over a
spin-polarized 300³ grid take 60–75 ms.

![The Sphere Integrals window: charge, moment and spin channels around the atoms of SrTiO3](docs/images/window-integrals.png)

### Volume rendering

**Objects → Volume Rendering** (also **Look…** next to the *Volume* check of the Style
panel, or the *Volume rendering* row of the Objects table) draws a field as a glowing
cloud. A ray from each pixel marches through the grid on the GPU; each step adds the color
of the value there and hides what is behind it by its opacity, both read from a transfer
function. The cloud is unlit, so its colors read like the color bar's.

- **Transfer function:** a color scale (Viridis, blue–white–red, spectrum, heat or gray)
  over a range of values, linear or logarithmic, and an opacity curve drawn over a
  histogram of the values. A click adds a point, dragging moves one, a right click removes
  it; *Ramp*, *Valley*, *Band* and *Flat* start the curve again. **Fit range** finds the
  range from the values, **Fit all** the scale and curve too: a logarithmic Viridis ramp
  for densities that span decades, a symmetric blue–white–red valley for signed data, the
  spectrum for potentials.
- **Density:** how much light the cloud absorbs per Å.
- **With the scene:** rays stop at atoms and other opaque surfaces, and the cloud blends
  with translucent isosurfaces, slices and polyhedra without sorting. When the grid spans
  the unit cell, it fills the boundary like the atoms.

The grid goes to the GPU once, as 16-bit floats (logarithms for a logarithmic scale), and is
sampled trilinearly; changing colors, range, curve or density only rewrites a uniform. Steps
are two thirds of the finest grid spacing, at most 640 a ray, and start at an offset that
changes every frame, so temporal anti-aliasing smooths the banding away. A 300³ grid
uploads in 41 ms; drawn over 2×2×2 cells at 1600×900, a frame takes 5.2 ms.

![Volume rendering of a 300³ charge density over 2×2×2 cells with the Volume Rendering window](docs/images/window-volume.png)

### Editing

**EDIT DATA** in the toolbar, or `Tab`, enters edit mode: the tool strip turns into the edit
tools (Select, Move, Turn, Add, Adsorb), a gizmo sits on the selection and a panel of exact
values opens over the 3D view. Outside edit mode the structure does not change.

- **Moving and turning:** drag an arrow of the gizmo along its axis, the square in the view
  plane, a ring about its axis or the outer ring about the view axis. From the keyboard, as
  in Blender: `G` moves and `R` turns with the mouse, `X` `Y` `Z` (or `A` `B` `C` for the
  lattice vectors) lock an axis, typed digits give an exact value (`G Z 1.5 Enter`),
  `Ctrl` snaps to 0.1 Å (1/24 of a lattice vector) or 5°, `Enter` or a click applies and
  `Esc` or a right click cancels. The panel moves by a shift in Å or in fractions of a, b,
  c and turns by an angle about an axis through the selection's middle. While a drag runs,
  structures of up to 5,000 atoms are rebuilt whole, so bonds and equivalent atoms follow;
  in larger ones only the selected spheres move until the edit is made.
- **Atoms:** `X` or `Delete` deletes the selection, `Shift+D` duplicates it and starts moving
  the copies, `E` changes its element from a periodic table. The Add tool (`Shift+A` picks
  the element) bonds a new atom to the atom clicked, pointing away from its neighbours (also
  those beyond the cell's faces), or
  places one where the click meets the plane through the selection; the panel's *Add* row
  places one at fractional or Cartesian coordinates.
- **Symmetry:** with **Keep symmetry** on (the default), an edit changes a site of the
  asymmetric unit and its equivalent atoms follow; a site moved off a special position
  grows into more atoms. Off, the next edit reduces the crystal to P1 and atoms change one
  by one.
- **Structure Data** (**Edit → Edit Data…**): the cell parameters, with the atoms keeping
  their fractional or their Cartesian positions (a volumetric grid spanning the cell
  stretches with it); the space group, by number or Hermann–Mauguin symbol, with the atoms
  made again from the sites, or **Reduce to P1**; and the table of sites (atoms for a
  molecule): label, element, x, y, z, occupancy and U_iso, edited row by row, with rows
  added and deleted. Values outside the crystal system of the group are pointed out.
- **New structures** (**File → New Structure…**, `Ctrl+N`): an empty crystal, with its
  cell and space group, or an empty molecule, in a new tab and in edit mode.
- **Selective dynamics:** the panel's *Fix* row fixes the selected atoms along x, y and z
  (or some of them) or frees them. Fixed atoms are marked in the 3D view, the Atoms table
  has a *Fixed* column, and POSCAR files carry the flags. **Select → Below Height** selects
  the atoms lower than a height along the slab normal, to fix the bottom of a slab.
- **Adsorption:** the Adsorb tool marks the sites of a slab's top face: top (circle), bridge
  (bar), fcc and hcp hollows (triangles up and down) and four-fold hollows (squares), one
  color per class of sites with the same surroundings ("bridge O–Ti (2) ×24"). Hovering a
  mark names its class; a click puts the molecule there, upright, its binding atom raised by
  covalent radii, and leaves it selected for the gizmo. The panel picks one of 26 ready
  molecules (H, O, OH, H₂O, CO, CO₂, NH₃, CH₃OH, OOH, COOH, C₂H₄, …) or a molecule open
  in another tab, bound through an atom chosen there, with a height (automatic or in Å), a
  turn about the normal and the depth below the top atom that counts as surface (surfaces
  of up to 1,000 atoms). Placed molecules are marked as adsorbates, so the sites stay those
  of the bare surface as more are added.
- **Undo:** every edit can be undone (`Ctrl+Z`) and redone (`Ctrl+Y` or `Ctrl+Shift+Z`),
  up to 200 steps per tab; the Edit menu names them ("Undo Move 3 atoms").

After an edit, the bonds, the display and the symmetry are found again: a million atoms
take about 0.33 s.

### Cell operations, doping and surfaces

**Edit → Transform…** opens one window with five tabs. Each operation is an edit of the
history (undone with `Ctrl+Z`), or opens its result in a new tab when **New tab** is ticked.
A dashed box with a′ b′ c′ shows the new cell in the 3D view, and the window gives its
parameters, volume and atom count before anything changes. After **Apply** the fields go
back to no change (copies 1 × 1 × 1, the identity matrix, no strain).

- **Cell:** a supercell (copies along a, b, c), or any matrix whose rows give the new
  vectors in terms of a, b, c, with an origin shift and presets (√2×√2 R45°,
  orthohexagonal, F → P, I → P). Fractional entries are allowed: copies that land on one
  another merge, and a matrix the structure does not repeat with is refused. The result is
  P1, its atoms still grouped by their sites. **Reduce** makes the Niggli-reduced cell (P1)
  or the standard conventional or primitive cell, which keep the space group found, with
  its sites; the box shows where the standard cell will lie and the window its space group
  and atom count. Labels, per-atom columns and displacement parameters come along with the
  atoms. Up to 10 million atoms.
- **Strain:** lengthen a, b and c by percentages (angles kept) or apply a strain tensor in
  Voigt order (percent). Atoms keep their fractional coordinates; the space group stays if
  all its operations still fit the cell, otherwise the crystal becomes P1. A volumetric
  grid follows the strained cell.
- **Doping:** choose among the selected atoms, all atoms of an element or of a site; take a
  count or a percentage; replace them with an element from the periodic table or remove
  them (vacancies). **Random** is reproducible from its seed; **Spread** picks each next
  atom as far as possible from those already chosen, across the cell's faces. **Preview**
  selects the atoms that would change, and **Apply** changes those. Replaced atoms form a
  new site. **Sort atoms by element** gives one block per element, as POSCAR files expect.
- **Slab:** a plane by its Miller indices (three, or four for hexagonal cells) or the
  (100), (110) and (111) presets; the window gives the interplanar spacing, the atoms per
  layer and the surface cell a′ b′ γ′. The crystal is cut from an oriented cell (a′ and b′
  in the plane), so any plane works, not only those along the axes. Each distinct cut is a
  termination, listed by its top and bottom planes ("O | O2Ti2") and marked when the faces
  match; the first matching one is chosen. Thickness is a number of layers or at least
  some Å, with vacuum above, the slab centred or at the bottom of the cell. **Same faces**
  trims planes off the top until it matches the bottom; a′ × b′ copies enlarge the surface;
  the bottom N layers can be fixed for selective dynamics. Before anything changes the
  window gives the atoms, layers, planes, thickness, vacuum and area, the two faces, and
  warns when the slab is not stoichiometric or, from the sites' oxidation states, has a
  dipole across it. The slab has c along the normal, a′ along x, and is P1, its atoms
  grouped by their sites; per-atom columns come along. A slab of a million atoms takes
  about 14 ms.
- **Interface:** the open crystal is the substrate, and the film is the crystal of another
  tab, both taken by their a–b face (cut slabs first). Supercells of both faces are matched
  up to a largest area within a length and an angle tolerance (Zur–McGill); the table lists
  each match by atoms, area, the strain of a′ and b′, the change of angle, the film's twist
  against the substrate and the cell counts ("27 : 28"), smallest first, and supercells of a
  match already listed are left out. The chosen match outlines the substrate cell in the 3D
  view. The strain goes to the film, the substrate or both (meeting halfway); the gap and
  the vacuum are set in Å. The result is one P1 structure: substrate, gap, film, vacuum.

Wyckoff positions of a supercell count atoms per standard cell, as for the cell itself (2a
and 4f in rutile supercells). Supercells are analyzed quickly: their pure translations are
found first and moyo is given the primitive cell. A cell that almost repeats, as a large
supercell with a few defects does, would take seconds to search and is not searched; the
Symmetry panel says so.

### Diffraction

**Utilities → Powder Diffraction Pattern…** (or **Electron Diffraction…**) brings the
**Diffraction** tab of the bottom panel to the front. Its patterns are of the crystal
shown; they are computed in the background and again after every edit.

- **Powder:** X-ray patterns from a Cu, Mo, Co, Fe, Cr or Ag anode (Kα1 with Kα2 at half
  intensity, or Kα1 alone) or at any wavelength, and neutron patterns at any wavelength,
  over a 2θ range. An intensity is |F|² times the multiplicity and the Lorentz–polarization
  factor (no polarization for neutrons), the largest peak 100. F sums the atoms with their
  occupancies and thermal factors (U_iso, B_iso, or U_eq of U_aniso); X-ray form factors
  come from the Doyle–Turner fits through the Mott–Bethe formula, neutron scattering lengths
  from Sears' table. Reflections at the same 2θ make one peak, and reflections the space
  group's rotations relate make one family with its multiplicity. Hexagonal and
  rhombohedral cells on hexagonal axes are indexed (h k i l).
- **Peak shape:** pseudo-Voigt peaks of a constant width or a Caglioti width (U, V, W),
  with a Lorentzian fraction η.
- **Plot:** the curve, the peaks as lines (Kα2 lighter), Bragg ticks under the axis and the
  hkl of the strongest peaks. The wheel zooms, a drag pans and a double click shows the
  whole range again; the pointer shows the nearest peak (2θ, d, intensity and its
  families), and a click marks it.
- **Table:** 2θ, d, h k l, multiplicity, |F| and intensity of every family; **Copy** copies
  it as tab-separated text.
- **Measured pattern:** an xy, xye or csv file (2θ and intensity; comments, a header,
  commas, semicolons and decimal commas are read) drawn over the calculated pattern at the
  same height.
- **Electron:** the kinematic zero-order Laue zone of a zone axis [u v w], at an
  accelerating voltage (relativistic wavelength) and a camera length (camera constant λL),
  out to a reach in Å⁻¹. Spot areas follow the intensities, and the inner spots are
  labelled where there is room; the pointer shows a spot's d, |g|, distance on the film
  and |F|. Double diffraction is not modelled, so kinematically forbidden spots stay dark
  (002 of silicon).
- **Files:** **Plot…** saves the plot shown as SVG, PDF or PNG, drawn for paper (white,
  640 × 400 points, PNG at 3×); **Peaks CSV…**, **Curve CSV…** and, for the electron
  pattern, **CSV…** save the tables.

The powder patterns match pymatgen's (XRDCalculator and NDCalculator, 2026.10.24): 67
reference patterns of 31 structures (Si, NaCl, rutile, thermal factors, and 26 COD
structures of every crystal system, with mixed and partial occupancies) agree to 10⁻⁵° and
10⁻⁶ of the intensities, 11,384 peaks in all. The references are in the repository, so the
tests run without pymatgen.

| | |
|---|---|
| ![Calcite powder pattern](docs/images/diffraction-powder.png) Calcite, Cu Kα1 + Kα2 (`--powder-plot`) | ![Silicon along 110](docs/images/diffraction-saed.png) Silicon along [1 1 0] at 200 kV (`--saed-plot`) |

![The Diffraction tab with the powder pattern of calcite](docs/images/window-diffraction.png)

### Structure analysis

**Utilities → Coordination & Bond Valence…**, **Radial Distribution…** and **Crystal Shape
(Wulff)…** bring the **Analysis** tab of the bottom panel to the front, with its **Sites**,
**RDF** and **Wulff** views. Sites and distributions are computed in the background and
again after every edit; a Wulff shape follows its table at once.

- **Sites:** one row per site (symmetry-equivalent atoms together): Wyckoff position,
  coordination number and neighbours, mean, shortest and longest bond, bond-valence sum,
  oxidation state and their difference, effective coordination number (Hoppe's ECoN) and
  weighted mean bond length, and of the coordination polyhedron its distortion index,
  quadratic elongation, bond angle variance, volume and shape. Neighbours are the bonds of
  the 3D view (in ionic structures, a cation's anions); the bonds of the selected row are
  listed with their lengths, and a double click centers the 3D view on the site. The global
  instability index is in the header.
- **Bond valence and oxidation states:** sums over every pair within 4 Å with Brese and
  O'Keeffe's parameters (b = 0.37 Å), as pymatgen forms them: pairs of two elements one of
  which they treat as electronegative (H, B, C, Si, N, P, As, Sb, O, S, Se, Te and the
  halogens), the more electronegative atom taking the valence as negative. So the Si of an
  aluminosilicate also gives up a little valence to its Al and Na neighbours. Oxidation states come from the file when
  every site has one; otherwise they are estimated as pymatgen's BVAnalyzer does: the most
  likely charge-neutral assignment from the sums, equivalent sites alike, with distances
  scaled by 1.015 for GGA-relaxed structures if asked. Each element's state can be set by
  hand.
- **RDF:** partial g(r) of every element pair, normalized by the number density, and their
  total, with occupancies as weights; Gaussian smoothing, range and step; running
  coordination numbers n(r) instead of g(r). Molecules and slabs get pair counts per Å. The
  pointer reads the curves, the wheel zooms, a drag pans and a double click shows the whole
  range.
- **Wulff:** a table of face families (h k l) and surface energies in J/m² or eV/Å²;
  **Low-index** adds the families with indices up to 1 that symmetry tells apart, and
  **Open…** reads a file. Families spread over the space group's rotations and the inversion;
  the shape is their intersection, drawn with each face in its family's color and turned by
  a drag. Beside it: each family's faces and share of the area, the area-weighted energy,
  the shape factor, the anisotropy and the radius of the sphere of equal volume. Clicking a
  family outlines its faces.
- **Files:** the site table, the distributions and the shape's table save as CSV, the
  surface energies as a file **Open…** reads back, and the RDF plot and the shape as SVG,
  PDF or PNG, drawn for paper.

Bond-valence sums and oxidation states match pymatgen's on 60 COD structures: the sums to
10⁻⁶, and the oxidation states of 48 structures (1,250 atoms) exactly, the other 12 refused
by both. The Wulff shapes of 9 crystals of five crystal systems match pymatgen's WulffShape
to 10⁻⁸ in area, volume, area fractions and the measures above. The radial distributions
are checked against the shells of fcc and rock salt.

| | |
|---|---|
| ![Calcite radial distribution](docs/images/analysis-rdf.png) Calcite, partial and total g(r) (`--rdf-plot`) | ![Nickel Wulff shape](docs/images/analysis-wulff.png) Nickel with illustrative surface energies (`--wulff-plot`) |

![The Analysis tab with the Wulff shape of nickel](docs/images/window-analysis.png)

### Molecular dynamics

**Utilities → Molecular Dynamics…** opens the **MD** view of the Analysis tab for the
trajectory shown. The file is read once in the background (a run of 100,000 frames of 8
atoms in 2 s); the rest is computed from what was kept of it.

- **Time:** plots one above the other on one time axis, picked at the left: potential
  energy, total energy, temperature, the length of every kind of bond (the mean, and a band
  from the shortest to the longest), and every distance, angle and dihedral measured in the
  3D view. A line marks the frame shown; a click goes to a frame, the wheel zooms (with
  `Ctrl` when the plots scroll), a drag pans and a double click shows the whole run.
- **Averages over:** the range of frames that means, displacements and distributions are
  taken from, typed in *From* and *To* or dragged by its limits in the plot, to leave out
  the time the run takes to settle. What is outside is drawn faint. The means and standard
  deviations over the range are listed at the left.
- **MSD:** the mean squared displacement of each element and of all atoms, averaged over
  every frame as the start (times up to half the range) or counted from the first frame, in
  space, in the a–b plane or along its normal, with the center of mass held if asked. A line
  fitted over the times you set gives the diffusion coefficient D = slope / 2d, next to the
  exponent of MSD ∝ tᵅ: where it stays below 0.5, the atoms only vibrate in place and no D
  is given. D needs the time step (*Δt* in the strip).
- **RDF:** the radial distributions of the RDF view, averaged over the range (1,000 frames
  of it at most, evenly picked).
- **Files:** every page saves as CSV and as SVG, PDF or PNG.

Energies and velocities come from the trajectory itself. Temperatures need velocities:

| File | Velocities | Degrees of freedom |
|---|---|---|
| ASE `.traj` | the momenta ASE writes, with the file's masses | 3N, less the fixed ones |
| Extended XYZ | a `momenta` column (ASE's units), or `vel`/`velo`/`velocities` | 3N, less the fixed ones |
| LAMMPS dump | `vx vy vz`; in `real` or `metal` units when the dump has `ITEM: UNITS` | 3N − 3 |
| XDATCAR, NEB folders | none: no temperature | |

When a file does not say its velocities' unit, the view shows the one it takes (Å/ps for
LAMMPS, Å/fs for extended XYZ) and lets you change it. Bonds are those of the first frame,
followed along continuous paths, so a bond that breaks shows as a band that runs away. Paths
are kept in memory up to 512 MB and 4,000 frames; of a longer run every n-th frame is kept
for the measurements, displacements and distributions, and the view says so.

### Trajectories

A trajectory opens like any file (**File → Open**, dropping it, the command line) and
plays in a strip under the 3D view:

| Format | Names | Read |
|---|---|---|
| VASP XDATCAR | `XDATCAR*`, `.xdatcar` | fixed cell and NPT runs (the header repeated before each block); the configuration number is the step |
| LAMMPS dump | `.lammpstrj` `.lammpsdump` `.dump`, `dump.*` | `dump atom` and `dump custom`: wrapped, scaled (`xs`) or unwrapped (`xu`) coordinates, image flags, an `element` column, orthogonal and triclinic boxes; atoms put in `id` order |
| XYZ / extended XYZ | `.xyz` `.extxyz` | a file of several frames; the cell may change per frame; `energy=` per frame |
| ASE trajectory | `.traj` | the ULM files of `ase.io.Trajectory` and `ase.io.write`: positions, the cell, pbc and the energy of each frame; `FixAtoms` and `FixCartesian` become selective dynamics; ASE's molecular dynamics give the step and Δt; a file of one frame opens as a structure |
| VASP NEB | a folder | the numbered folders `00`, `01`, … (CONTCAR, else POSCAR): **File → Open NEB Folder…** or the folder on the command line |

Compressed trajectories open too. LAMMPS numbers atom types: their elements come from the
dump's `element` column, else from the masses of a data file in the same folder, else the
window asks (on the command line: `--lammps-types 1=Ti,2=O`).

- **Streaming:** the first frame shows at once while the frames are found in the
  background; frames are then read from disk as they are needed and prepared ahead of the
  one shown, so a trajectory larger than the memory plays. Every frame holds the same
  atoms; the cell may change.
- **The strip:** first, previous, play/pause, next and last frame; the frame and the count
  (a `…` while frames are still being found); a slider; the time, the file's step and the
  frame's energy (ASE trajectories, extended XYZ `energy=`); frames per second; LOOP, ONCE or BOUNCE. `Space` plays and pauses, `←` and `→` step
  (`Shift` for 10 frames). Each tab keeps its own playback.
- **Atoms at the cell's faces:** an atom that vibrates about a face keeps its place and its
  copy on the opposite side, as in the first frame, until it is more than 2 Å (or a quarter
  of the cell) from where it began; from then on it is drawn inside the cell. Bonds are
  still found for every frame.
- **Options:** *Unwrap* lets atoms leave the cell along continuous paths (from the file's
  image flags, or counted frame by frame); *Keep bonds* keeps the first frame's bonds and
  only moves the atoms, much faster for large solids (by default bonds are found again for
  every frame); *Trails* draw where the selected atoms were over the last frames, fading
  into the background; *Steps between frames* smooth slow playback; *Δt* turns steps into
  fs or ps (an ASE trajectory of molecular dynamics fills it in).
- The selection and hidden atoms stay with their atoms from frame to frame. Polyhedra,
  hydrogen bonds, vectors, labels and measurements follow the frame; the panels catch up
  when playback pauses. Editing a frame, or drawing a phase over it, keeps that frame as a
  structure of its own.
- A project keeps the trajectory's path, the frame shown and the playback settings (not the
  trajectory itself), and opens it again at that frame; if the trajectory has moved, the
  frame saved in the project is shown.

A 1,026,895-atom XDATCAR (24 frames, 912 MB) opens in 0.18 s and its frames are found in
0.42 s; a frame decodes in 28 ms. With *Keep bonds* it plays at 14–16 frames per second,
with bonds found every frame at 3.6. The same atoms as an ASE trajectory (600 MB) open in
56 ms, the file's table gives every frame's place at once, and a frame decodes in 13.5 ms
(19 frames per second with *Keep bonds*; see [Benchmarks](#benchmarks)).

**File → Save Trajectory As…** writes the frames again as an XDATCAR, an extended XYZ, a
LAMMPS dump or an ASE trajectory (on the command line, by the name's extension): all frames
or a range with every n-th, unwrapped if asked, with a progress bar. Extended XYZ and ASE
trajectories keep each frame's energy; ASE reads the `.traj` files back and can append to
them, and fixed atoms go in as `FixAtoms` (or `FixCartesian` when fixed along some axes).
*Save Structure As* still writes the frame shown.

### Video and camera keys

**File → Export Video…**, or VIDEO… on the strip, renders a video:

| Format | Made by | Notes |
|---|---|---|
| AV1 MP4 | built in (rav1e) | royalty-free; plays in current browsers and players |
| H.264 MP4 | ffmpeg, if it is on the path | greyed out without ffmpeg |
| GIF | built in | a palette per frame, at most 50 fps, looping |
| PNG sequence | built in | `name_00001.png`, `name_00002.png`, … |

The window sets the size (720p, 1080p, 1440p, 4K, the view's size, or any up to 8,192
pixels a side), the frames (first, last, every n-th), frames per second and quality, and
can write the frame, time and step into a corner. Every frame is rendered like an exported
image, at full quality, while the window stays responsive; a progress window shows the
time left, and *Stop* keeps a valid video of the frames made so far. The frame shown and
the view come back afterwards.

- **Camera keys:** ◆ KEY on the strip (or `K`) keeps the current view at the frame shown.
  Keys show as diamonds on the slider: a click goes to one, a drag moves it, a right click
  deletes it. Between keys the camera moves along a smooth curve and eases in and out at
  the first and last key; the views play back while the trajectory plays and in the video.
- **Turntable:** in the strip's options, the view turns by a number of degrees around the
  vertical over the whole timeline, on top of the keys, so a loop closes. *Camera follows
  the keys* can be turned off to look around while playing.
- **Without a trajectory:** **View → Camera Animation** (or *Export Video*) shows the strip
  for a camera move alone, 120 frames at 30 fps by default; its length is set in the
  options, and its close button keeps the keys.
- Each tab keeps its own keys, and a project saves them with the turntable and the camera
  animation's length and speed.

A 1280x720 AV1 frame of a small run takes about 0.2 s, a 1080p frame of 1,026,895 atoms
0.78 s (see [Benchmarks](#benchmarks)).

### Vibrational modes

phonopy's `band.yaml`, `mesh.yaml` and `qpoints.yaml` (compressed too, and other YAML
files phonopy wrote) open like structure files: the tab shows the primitive cell, and the
**MODES** tab of the bottom panel lists the q-points (with the band path's Γ, X, … and
distances, or the mesh's weights) and the bands of the one picked, in THz, cm⁻¹ or meV.
Imaginary frequencies, which phonopy writes as negative, show as `1.503i`; degenerate
bands are marked `×2`, `×3`. A `qpoints.yaml` has no structure of its own: it takes the
cell of a `phonopy.yaml`, `phonopy_disp.yaml`, `band.yaml` or `mesh.yaml` of the same run
beside it. Lengths in Bohr (QE, ABINIT and other calculators) become Å.

- **A mode moving:** a click on a band shows it in the smallest diagonal supercell its q
  repeats in (2×1×2 cells for X of an fcc cell; up to 100 cells along an axis), one
  period looping on the playback strip, which reads the phase angle. Displacements
  follow phonopy's MODULATION exactly (mass-weighted, the phase fixed on the largest
  component), so the frame at phase 0 is phonopy's modulated supercell.
- **Settings:** the largest displacement of any atom (Å), the phase, frames of a period,
  the supercell taken more times along a, b or c, and arrows along each atom's
  displacement (they move with the atoms and keep their length when the amplitude
  changes). **REST CELL** shows the primitive cell again.
- The mode plays like any trajectory: *Keep bonds* keeps the bonds of the cell at rest,
  camera keys and **Export Video…** work, and **Save Trajectory As…** writes the period
  with the displacement pattern as a column.
- A file without eigenvectors lists its frequencies and says how to get the modes
  (phonopy's `--eigvecs`, `EIGENVECTORS = .TRUE.`).
- A project keeps the file's path, the mode shown, its settings and the place in the
  period, and makes the mode again on opening.

A 158.5 MB `mesh.yaml` (64,000 q-points of a 40×40×40 mesh, with eigenvectors) opens in
0.19 s, and its last mode, in 40×40×40 cells of 128,000 atoms, shows in 0.25 s (see
[Benchmarks](#benchmarks)).

### DFT and quantum-chemistry files

The output of six programs opens like a structure file. The program is recognized by what
the file says, whatever it is called (`.out` and `.log` tell nothing), and compressed files
open too:

| Program | File | Read for each step |
|---|---|---|
| VASP | `vasprun.xml` | energy, forces, stress; vibrational modes |
| VASP | `OUTCAR` | energy, forces, stress, total and atomic moments (non-collinear too); vibrational modes |
| Quantum ESPRESSO | output of `pw.x` | energy, forces, stress, total and atomic moments |
| CASTEP | `.castep` | energy, forces, stress, moments |
| FHI-aims | its output | energy, forces, stress, total moment |
| Gaussian | `.log`, `.out` | energy, forces, spin densities; vibrational modes |
| ORCA | its output | energy, forces, spin densities; vibrational modes |

- **Opening:** the tab shows the last structure. A run of several steps (a relaxation,
  molecular dynamics) plays on the strip under the 3D view like any trajectory: unwrapping,
  trails, the MD view, **Export Video…** and **Save Trajectory As…** work on it.
- **The CALCULATION tab** of the bottom panel gives the program and how the run ended
  (relaxed, converged, cut short, failed), what was calculated (functional, cutoff,
  k-points, spin, …), and a table of the steps: energy, its change, largest force,
  pressure, moment and electronic iterations. Beside it, the energy and the largest force
  are plotted against the step. A click on a row or in the plot goes to that step; the table
  saves as CSV and the plot as SVG, PDF or PNG.
- **Energies** are in eV, extrapolated to zero smearing where the program gives that value
  (as ASE takes it; the free energy is beside it), and in hartree too for Gaussian and
  ORCA. Forces are in eV/Å, pressures in GPa.
- **Forces and moments** are per-atom columns of the step shown: the Vectors window draws
  them and the Atoms table lists them.
- **Vibrational modes** of a frequency calculation are in the MODES tab, in THz, cm⁻¹ or
  meV, and move as phonopy's do, in a molecule without a cell too.
- **A file cut short**, by a run that stopped or still goes on, opens with the steps it has,
  and the tab says so.
- A project keeps the file's path and the step or mode shown.

Input files of the same programs (`pw.x`, `.cell`, `geometry.in`, `.gjf`, `.inp`) open as
structures, and **Save Structure As** writes them. When the tab's structure came from an
input file of the same program, its cutoffs, k-points, method and comments stay as they
were and only the structure is replaced; otherwise a short file is written in which the
values to choose are marked `placeholder`. VASP's input is the POSCAR.

### Panels and tabs

Next to Output and Log, and the 2D Map, Diffraction, Analysis, Modes and Calculation tabs
described above, the bottom panel has three more tabs:

- **Atoms:** every atom in one table: site, element, fractional and Cartesian coordinates,
  occupancy, Wyckoff letter, the axes an atom is fixed along (selective dynamics), and up
  to four per-atom columns of the file. Only the rows in
  view are laid out, so a million rows scroll smoothly. Click a header to sort, again to
  reverse. The filter takes names and row ranges, which widen it (`Ti O1`, `#1-100`), and
  conditions, which narrow it (`z>0.5` fractional, `Z<=3` in Å, `occ<1`). Clicking a row
  selects the atom in the 3D view (`Shift` a range, `Ctrl` toggles, double click centers
  on it); atoms selected in the view are marked in the table. **COPY** copies the rows as
  tab-separated text, **SELECT** selects the rows shown.
- **Summary:** title, file, formula and Z, space group, cell, volume, density and atom
  counts.
- **Symmetry:** space-group symbols (short and full Hermann–Mauguin, Hall), crystal system,
  class and Bravais lattice, the Wyckoff positions occupied with their site symmetry, and
  every operation with what it does in space (rotation axis, mirror, glide, screw, center).

Each tab of the document strip keeps its own view: camera, style, colors, lighting,
selection, hidden atoms, phases and objects. A file opened in a new tab starts with the
look set in [Preferences](#preferences); a structure made from the one shown (a slab, a
supercell) keeps its look. Only the shown tab is on the GPU; switching uploads it again (26 ms for a million
atoms and 3.7 million bonds). `Ctrl+Tab` and `Ctrl+Shift+Tab` (or `Ctrl+PageDown` and
`Ctrl+PageUp`) switch tabs, `Ctrl+W` closes one.

![Atoms table filtered to 100,949 of 1,026,895 atoms](docs/images/window-atoms.png)

### Phases

**ADD PHASE...** in **Objects → Phases** (or `--phase` on the command line) draws another
structure in the same scene. The **Phase** window places it by directions: a direction
[uvw] of the phase lies along a direction of the first structure, a second direction of the
phase turns toward a second direction of the first, and the phase's origin sits at
fractional coordinates of the first cell. Each phase has its own visibility, style (ball &
stick, space filling, polyhedral, wireframe, stick) and boundary in its own cell. Hover
cards name the phase of an atom and give its coordinates in that phase's cell; measurements
work across phases. The first phase is the structure the tab opened with: the Bonds,
Boundary and Symmetry windows are about it. Bonds are not searched between phases, and
per-atom file columns (forces, moments) come from the first phase only.

![A project with three phases, its Phase window and the Summary panel](docs/images/window-phases.png)

### Projects

A project file (`.mergen`) holds one tab: a ZIP archive of `project.json` and the structure
files the phases came from, byte for byte, so it opens on any machine and atoms keep their
order. `project.json` keeps each phase's source, boundary, bond rules, visibility, style and
placement, and the view: camera, style, radii, colors (per element too), lighting,
background, labels, polyhedra, lattice planes, hydrogen bonds, ellipsoids, vectors,
measurements, the Atoms filter, the isosurfaces (field, levels, colors), the slices
(planes, fields, colors, contours) with the slice shown in the 2D map, the fields made by
formulas, the sphere integrals' spheres and radii, and volume rendering (field, colors,
range, opacity curve, density). Volumetric data travels in its source file; other files
the isosurfaces are colored by or formulas read are kept too, and fields made by formulas
are made again on opening. A structure that was edited, or made with **File → New
Structure**, travels as a native record next to its source file: every number exactly as
it was (atoms, sites, symmetry operations, per-atom columns), and a volumetric grid that
followed a new cell keeps its box. A
source file that is gone when saving is written as CIF (or XYZ without a cell) instead, or
as a CHGCAR, LOCPOT or ELFCAR (else XSF) when it held volumetric data. Opening a project opens a new tab named after it. Settings
a project lacks or gets wrong keep their current value, with a note in the Log panel. A
trajectory is not copied into the project: its path, the frame shown and the playback
settings are kept, with the frame itself as a record; so is a phonopy file, with the mode
shown and its settings. Camera keys, the turntable and a camera animation are kept too. Projects over 4 GiB are written as ZIP64.

### Exporting images

**File → Export Image** (or the toolbar's export button) renders the 3D view at 1, 2 or 4
times its size, at 4K, 8K or 16K width, or at any size up to 16,384 pixels a side, as PNG
(8 or 16 bit), TIFF (16 bit) or OpenEXR (linear half float). The image is rendered in tiles
of 2048 pixels with margins, so ambient occlusion and outlines run across tile edges
without seams; lines, rings, labels and outlines grow with the image. A transparent
background and the DPI stored in the file (300 by default) can be set. The window stays
responsive and shows the progress.

**SVG** and **PDF** in the same window write the scene as vector shapes that stay sharp at
any zoom and can be edited in Inkscape or Illustrator: atoms, bonds, the cell, polyhedra,
lattice planes, arrows, measurements and labels, painted back to front. Only what can be
seen is written (a picture of object ids finds it, at up to 4096 pixels a side), so a view
of a million atoms gives the atoms on its surface; lines are clipped where atoms hide them.
Shapes follow the lighting: gradients in Realistic and Classic, stepped tones in Toon, flat
fills with darker lines in Pastel. Isosurfaces, slices and volume rendering go in as two
pictures, one under the shapes and one over them. Labels and measured values stay text.
The size sets the coordinates and the dpi the page: a pixel is 72/dpi points. Ambient
occlusion, shadows, depth of field and selection marks are left out.

### Path tracing

**RENDER** on the toolbar (or **File → Render Image…**, or `--render`) turns the 3D view
into a path-traced picture: light bounces between the atoms, shadows are soft and glossy
surfaces reflect their surroundings. Samples add up while the view is still, and the
picture starts over as soon as it changes; the window keeps responding, because the GPU's
work is split into slices that fit the frame. The view stops at 256 samples (*Stop at*).
Lines, slices, volume rendering, labels and marks are drawn over the picture as in the
ordinary view.

The **Render** window sets:

- **Light:** a *Studio* with a soft key light and fill (it turns with the camera), a
  *Sky* with a sun, a plain *Gradient*, or an *HDR image* of your own (`.hdr`, `.exr`,
  shrunk to 2048 pixels wide). Intensity, a turn around the vertical for the sky and
  images, and whether the surroundings show behind the scene instead of the background
  color.
- **Materials** of atoms, bonds, polyhedra (and lattice planes), isosurfaces and arrows:
  *Matte*, *Glossy* (a clear coat over the color), *Metal* or *Glass*, each with a
  roughness. **Properties › Atoms** gives single elements a material of their own.
- **Camera and quality:** depth of field with a lens radius in Å and the distance in focus
  (the camera's target by default), the bounces of a path (6), and *Remove noise*: a
  filter of our own that smooths the noise along surfaces, guided by their color, normal
  and depth.
- **Image:** the size and file of **Export Image** (PNG, TIFF, EXR; a transparent
  background too) and the samples per pixel. **Render image…** renders it in tiles of
  1024 pixels with margins, so the denoiser runs across tile edges without seams.

Rays are traced in software in a compute shader, through a bounding volume hierarchy built
on the CPU in parallel: spheres, ellipsoids, pies, bonds and arrows are hit exactly,
surfaces as triangles. So it runs on every GPU, a software adapter included. A project keeps
the render settings: light (the path of an HDR file, not the file), materials, samples,
bounces, denoising and depth of field.

### Command palette

`Ctrl+K`, or a click on the **Run command…** field in the top right corner, opens the
command palette. Type parts of words, in any order (`exp im` for *Export Image*, `sel ti`
for *Select Element Ti*), pick with `↑` `↓` or the mouse, run with `Enter`, leave with
`Esc`. It finds every command of the menus, the windows, tools, drawing styles and panels,
and also the open tabs, the recent files and selections of the open structure by element,
site or Wyckoff position. A row shows the command's keys; a command that cannot run now is
dimmed and says why. The commands used last come first.

![The command palette over a crystal structure](docs/images/window-palette.png)

### Preferences

**Edit → Preferences…** (`Ctrl+,`) has three pages:

- **General:** the size of the interface (80 to 200 %, also `Ctrl` with `+`, `-` and `0`),
  whether the files opened and the last folder are remembered (**File → Open Recent** lists
  the last 12; *Forget* clears them), and whether the window opens where it was closed, with
  the same size, panels and rulers.
- **New structures:** the style, light, projection, background and element colors a
  structure is opened with, set there or taken from the structure shown. Projects keep their
  own look.
- **Shortcuts:** every command with its keys. Click a key and press the new one, `+` adds
  one, `×` takes one off, and *reset* brings the default back. If the key belongs to another
  command, Preferences asks before moving it there. The filter finds commands by name or key
  (`ctrl+s`). `Ctrl+C`, `Ctrl+X` and `Ctrl+V` belong to text fields.

![The shortcut editor](docs/images/window-shortcuts.png)

The settings are kept in `%APPDATA%\MERGEN3D\settings.json` (Linux:
`~/.config/mergen3d/settings.json`), or in a `settings.json` next to the program if there is
one, so that the unpacked zip can be carried around. `--settings FILE` uses another file and
`--no-settings` none. `--offscreen`, `--video` and `--benchmark` never read the settings, so
their results are the same on every machine, and options on the command line win over them.
A file that cannot be read is kept aside under another name.

### Mouse

| Action | Effect |
|---|---|
| Left drag | Tool on the left strip: rotate (default), magnify, translate; box select with the Select tool, lasso with `Alt` |
| Click | Select the atom (or both atoms of a bond); `Shift` or `Ctrl` adds to the selection. With a measuring tool, pick the atoms to measure |
| Hover | Card with the atom's site, position, occupancy and Wyckoff position, or the bond length |
| Double click | Turn around the atom (or bond) clicked; on empty space, fit to window |
| Right or middle drag | Translate |
| Wheel | Zoom |
| Toolbar `a` `b` `c` | View along an axis (animated) |

The Output panel lists the selection, with the distance when exactly two atoms are selected.

### Keys

These are the defaults; all but the keys that work while atoms are being moved or turned can
be changed in [Preferences](#preferences).

| Key | Effect |
|---|---|
| `Ctrl+K` | Command palette |
| `R` `Z` `T` `S` `H` | Rotate, magnify, translate, select and hide tools |
| `D` `A` `E` | Distance, angle and dihedral tools |
| `1` `2` `3` `4` `5` | Ball & stick, space filling, polyhedral, wireframe, stick |
| `Tab` | Enter or leave edit mode |
| `G`, `R` (edit mode) | Move, turn the selection; then `X` `Y` `Z` or `A` `B` `C` lock an axis, digits type a value, `Ctrl` snaps, `Enter` applies, `Esc` cancels |
| `X` or `Delete`, `Shift+D`, `E`, `Shift+A` (edit mode) | Delete, duplicate, change the element of the selection; pick the element to add |
| `Ctrl+Z`, `Ctrl+Y` or `Ctrl+Shift+Z` | Undo, redo an edit |
| `Ctrl+A`, `Esc`, `Ctrl+I` | Select all, none, invert the selection |
| `Ctrl+H`, `Ctrl+Shift+H` | Hide the selected atoms, show all |
| `Home` | Fit to window |
| `Space`, `←` `→`, `Shift+←` `Shift+→` | Play or pause a trajectory, step one frame, step 10 frames |
| `K` | Keep the view as a camera key at the frame shown |
| `Ctrl+N` | New structure |
| `Ctrl+O` | Open a file in a new tab |
| `Ctrl+S` | Save the project |
| `Ctrl+Shift+S` | Save the structure as… |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Next, previous tab (also `Ctrl+PageDown`, `Ctrl+PageUp`) |
| `Ctrl+W` | Close the tab |
| `Ctrl+,` | Preferences |
| `Ctrl` with `+`, `-`, `0` | Larger interface, smaller interface, 100 % |

The letters on the tool strip show each tool's key. **View → Rulers** hides or shows the Å
rulers. **Edit → Select** picks the atoms of an element, a site, a Wyckoff position, or those
equivalent by symmetry to the selected ones.

### Gallery

Rendered with `--offscreen 1280x800`; the files are in [docs/images](docs/images).

| | |
|---|---|
| ![Realistic lighting](docs/images/srtio3-realistic.png) Realistic | ![Classic lighting](docs/images/srtio3-classic.png) Classic |
| ![Stylized lighting](docs/images/srtio3-stylized.png) Stylized, Toon | ![Pastel lighting](docs/images/srtio3-pastel.png) Stylized, Pastel (`--lighting pastel`) |
| ![SVG export](docs/images/vector-pastel.svg) An SVG file written by *Export Image*: shapes and text, not pixels | ![Selection and labels](docs/images/labels-selection.png) Selection and labels |
| ![1,026,895 atoms](docs/images/million-atoms.png) 1,026,895 atoms | ![Molecular crystal](docs/images/molecular-crystal.png) Whole molecules beyond the cell (COD 7229365) |
| ![Mixed Fe/Ni sites](docs/images/mixed-sites.png) Mixed Fe/Ni sites as pies (pentlandite, COD 9000076) | ![Space filling](docs/images/space-filling.png) Space filling |
| ![TiO6 polyhedra](docs/images/polyhedra.png) TiO₆ polyhedra (`--style poly`) | ![Displacement ellipsoids](docs/images/ellipsoids.png) 50 % displacement ellipsoids (COD 7229365) |
| ![Lattice planes](docs/images/lattice-planes.png) (1 1 1) and (1 -1 0) planes through bonds | ![Measurements](docs/images/measurements.png) Distance, angle and dihedral in rutile |
| ![Magnetic moments](docs/images/magnetic-moments.png) Antiferromagnetic moments from a magnetic CIF | ![Phases](docs/images/phases.png) Rutile with a polyhedral rutile phase and a space-filling water molecule over it |
| ![Bond charge in silicon](docs/images/isosurface-density.png) Translucent charge density isosurface of silicon, filling the boundary | ![Positive and negative lobes](docs/images/isosurface-lobes.png) Positive and negative lobes of a magnetization, cut at the boundary (`--style stick`) |
| ![Colored isosurface](docs/images/isosurface-colored.png) A charge density isosurface colored by the magnetization (`--color-by magnetization`) | ![Slices](docs/images/slices-3d.png) (1 1 0) and (0 0 1) slices on a logarithmic heat scale under a translucent isosurface (`--slice 1,1,0 --slice 0,0,1:0`) |
| ![2D map](docs/images/slice-map.png) The (1 1 0) slice as a 2D map with eight contours (`--map-image`) | ![Volume rendering of silicon](docs/images/volume-silicon.png) The charge density of silicon by volume rendering; rays stop at the atoms (`--volume`) |
| ![Volume rendering](docs/images/volume-rendering.png) A 300³ charge density by volume rendering over 2×2×2 cells, on a logarithmic Viridis scale (`--volume --style wire --boundary 0:2`) | ![TiO2 (110) slab with CO](docs/images/slab-adsorption.png) A rutile (110) slab, 3 × 2 cells, with CO on a top Ti site (`--slab 110 --supercell 3x2x1 --adsorb CO@top:3`, saved and drawn) |
| ![Path-traced polyhedra](docs/images/path-traced-polyhedra.png) Path traced, 512 samples, studio light (`--style poly --render --samples 512`, 3.8 s) | ![Path-traced depth of field](docs/images/path-traced-focus.png) Path traced under the sky, focused on the nearest edge (`--render --environment sky --aperture 1.2 --focus 37`) |

## Benchmarks

```sh
mergen3d --supercell 59 --benchmark 600 --no-vsync          # windowed, with the UI
mergen3d --supercell 59 --offscreen 2560x1440 --benchmark 600 # no window
mergen3d --demo --benchmark 60 --show bonds --window-shot window.png  # the whole window
```

Phase 2 results on the reference machine (RTX 3050 8 GB, i3-12100F, Vulkan), realistic
lighting, camera turning every frame (Phase 3a, with the transparency pass in the frame:
77.6 FPS at 1080p and 69.9 at 1440p, within run-to-run spread):

| Scene | Mode | FPS |
|---|---|---|
| 1,026,895 atoms, 3,738,594 bonds | offscreen 2560x1440 | 71.2 (14.0 ms/frame) |
| 1,026,895 atoms, 3,738,594 bonds | offscreen 1920x1080 | 78.6 |
| 1,026,895 atoms, 3,738,594 bonds | window 1600x900, UI included, no vsync | 84.4 (p99 17.3 ms) |
| 135,000 atoms drawn 2x2x2 (1.1 M spheres, 3.9 M bonds) | offscreen 1920x1080 | 74.2 |

With the Atoms table open on all 1,026,895 rows (Phase 3b), the window runs at 84.2 FPS
(83.6 with it closed).

Trajectories (Phase 7a), timed with `--offscreen 800x600 --benchmark 12 --play` on a
1,026,895-atom XDATCAR of 24 frames (912 MB):

| Step | Time |
|---|---|
| Opening (header and first frame) | 178 ms |
| Finding the 24 frames | 418 ms (2.2 GB/s) |
| Decoding one frame | 28 ms |
| A frame with bonds found again | 282 ms (3.6 frames/s) |
| A frame with *Keep bonds* | 47 ms (14.2 frames/s; 16.4 shown in the window at 30 fps asked) |

The same frames as an ASE trajectory (Phase 7d; 600 MB, written in 0.8 s):

| Step | Time |
|---|---|
| Opening (header and first frame) | 56 ms |
| Finding the 24 frames (the file's table; each frame's JSON checked) | 0.3 ms |
| Decoding one frame | 13.5 ms |
| A frame with bonds found again | 291 ms (3.4 frames/s) |
| A frame with *Keep bonds* | 32 ms (19.0 frames/s) |

Videos (Phase 7b), made with `--offscreen` and `--video`; every frame is rendered at full
quality and then encoded:

| Video | Frames | A frame | File |
|---|---|---|---|
| 320 atoms, 1280x720 AV1, turntable and corner label | 100 | 202 ms | 4.2 MB |
| 320 atoms, 480x270 GIF | 50 | 14 ms | 1.4 MB |
| 1,026,895 atoms, 1920x1080 AV1, *Keep bonds* | 24 | 779 ms (284 ms rendering) | 3.3 MB |
| 1,026,895 atoms, 1920x1080 AV1, bonds found every frame | 24 | 897 ms (297 ms rendering) | — |

Vibrational modes (Phase 7c), timed with `--offscreen` and `--mode` on a `mesh.yaml` that
phonopy wrote for a NaCl model on a 40×40×40 mesh without symmetry (64,000 q-points, with
eigenvectors, 158.5 MB):

| Step | Time |
|---|---|
| Opening (header, every q-point's frequencies; the scene included) | 0.19 s |
| The last q-point's mode in 40×40×40 cells (128,000 atoms): eigenvectors, displacements, bonds, upload | 0.25 s |
| A frame of that mode with *Keep bonds* | 4.2 ms (185 frames/s prepared) |
| An 800x600 AV1 frame of NaCl at X (8 atoms, arrows) | 85 ms |

The displacements match phonopy's modulations to 7·10⁻¹⁰ Å.

The target was 60 FPS with 1M atoms and about 2M bonds. Phase 0 drew plainly shaded spheres
only (421 FPS at 1440p); these numbers include bonds, ambient occlusion, shadows, temporal
anti-aliasing and tone mapping.

Reading large files (`cargo bench -p mergen3d-io`), 1,026,895 atoms:

| Format | Size | Read |
|---|---|---|
| extended XYZ | 55.5 MB | 182 ms |
| POSCAR | 71.9 MB | 270 ms |
| CIF (P1) | 59.6 MB | 1.33 s |

Writing the same structure as extended XYZ takes 283 ms. Opening a 1M-atom XYZ file in the
app (read, build, GPU upload) takes about 0.2 s; the target is under 2 s.

Editing (Phase 5a), 1,026,895-atom supercell: while 1,000 atoms are dragged with the gizmo, a
frame takes 6.5–7.3 ms (the target was 60 FPS). Moving the 205,379 Sr atoms and showing the
result (bonds, display model, symmetry, GPU upload) takes 0.33 s, moving 1,000 atoms 0.31 s;
the target was 0.3 s. Bonds are found again in 0.12 s and the GPU upload takes 0.06 s.

Cell operations and doping (Phase 5b):

| Task | Atoms | Time |
|---|---|---|
| Build a 59×59×59 SrTiO3 supercell | 1,026,895 | 35 ms (0.43 s to show it) |
| Search the symmetry of a 32×32×3 rutile supercell | 18,432 | 10 ms (4.6 s before) |
| Show that supercell after the edit (symmetry, bonds, display, GPU upload) | 18,432 | 0.22 s |
| Spread 1,000 dopants among 1,000,000 atoms | 1,000,000 | 0.22 s |
| Spread 1,000 Nb among the Ti of the SrTiO3 supercell, in the app | 205,379 | 0.11 s |

Volumetric data (synthetic charge densities written by
`cargo run --release -p mergen3d-io --example synthetic_chgcar -- N CHGCAR [--spin]`):

| Task | Grid | Time |
|---|---|---|
| Read a CHGCAR (491 MB) | 300³ | 0.40 s |
| Read a spin-polarized CHGCAR (611 MB) | 256³ × 2 | 0.47 s |
| Open a spin-polarized CHGCAR in the app (983 MB: read, bonds, GPU upload) | 300³ × 2 | about 1 s |
| Recompute an isosurface (555,000–865,000 triangles) | 256³ | 12.4 ms (median) |
| Recompute an isosurface filling 2×2×2 cells (7.6 million triangles) | 300³ | 135 ms |
| Sample three slices through 2×2×2 cells (2,658,825 samples) | 300³ × 2 | 42 ms |
| Make a field by a formula (`diff=A-B`) | 300³ × 2 | 28 ms |
| Integrate over spheres around the five atoms (charge, moment, spin up and down) | 300³ × 2 | 60–75 ms |
| Upload a grid for volume rendering (16-bit) | 300³ | 41 ms |
| Volume rendering over 2×2×2 cells, offscreen 1600x900 | 300³ | 5.2 ms/frame (194 FPS) |

The targets were under 2 s to open a 300³ CHGCAR and under 30 ms to recompute a 256³
isosurface. `cargo test --release -p mergen3d-io --test large_grids -- --ignored` and
`cargo test --release -p mergen3d-render --test headless -- --ignored` measure them.

Exporting images of the 8,640-atom demo: 1920x1080 TIFF or EXR in 0.2 s, 7680x4320 PNG in
5.3 s, 16384x9216 PNG in 18.4 s and EXR in 15.8 s.

Path tracing (Phase 9a), studio light, 6 bounces, denoised; timed with `--offscreen`,
`--image` and `--render`, and in the window (1211x503 view) from the Render window's
readout:

| Scene | Task | Time | Target |
|---|---|---|---|
| Demo, 8,640 atoms (42,373 shapes) | 1920x1080, 256 samples | 13.8 s (18.5 samples/s at 1080p) | under 30 s |
| Demo | the preview in the window | 40.7 samples/s (12 at 1080p) | 8 at 1080p |
| Demo | 3840x2160, 1,024 samples | 202 s | under 10 min |
| 975,560 atoms (4,548,303 shapes) | the hierarchy | 0.96 s | under 3 s |
| 975,560 atoms | 1920x1080 | 11.1 samples/s | 2 samples/s |
| 975,560 atoms | the preview in the window | 29.8 samples/s (8.7 at 1080p) | — |
| 135 atoms (793 shapes) | 1280x720, 256 samples | 2.0 s (56.7 samples/s at 1080p) | — |

Vector images (Phase 9b), Realistic lighting, timed with `--offscreen` and `--image`:

| Scene | Size | Shapes written | SVG | PDF | Target |
|---|---|---|---|---|---|
| Demo, 8,640 atoms | 1920x1080 | 23,437 | 0.1 s (9.1 MB) | 0.2 s (2.9 MB) | under 2 s |
| 975,560 atoms | 1920x1080 | 320,326 | 0.5 s (36 MB) | 0.8 s (13 MB) | under 10 s |
| 48³ spin-polarized CHGCAR, isosurfaces, labels | 1000x800 | 95, 15 texts, 2 pictures | 0.2 s | 0.2 s | — |

## Layout

```
crates/
  core/      data model: elements and color schemes, lattice, sites and atoms, symmetry
             operations, bond search, display model (boundary, completion), structure
             edits and their undo history, cell changes and doping, slabs, interfaces
             and adsorption sites, volumetric grids, formulas, sphere integrals,
             vibrational modes in commensurate supercells
  symmetry/  space-group detection (moyo), operations from Hall/H-M symbols and numbers
  geometry/  geometry on atom positions: convex hulls and polyhedra, displacement tensors,
             lattice planes, hydrogen bonds, measurements; marching cubes (CPU reference),
             slice planes and frames, contour lines
  io/        file formats, format detection, compression, ZIP archives (project files),
             trajectories, phonopy's YAML files of modes, outputs and inputs of DFT and
             quantum-chemistry programs
  analysis/  diffraction: scattering tables, structure factors, powder X-ray and neutron
             patterns, peak shapes, electron diffraction, measured patterns; bond valence
             and oxidation states, radial distributions, Wulff shapes; temperature,
             displacements and diffusion of molecular-dynamics runs
  render/    wgpu deferred renderer: ray-cast impostor spheres and bonds, GPU occlusion
             culling, ambient occlusion, shadows, TAA, picking, SDF labels, GPU isosurfaces,
             slices, volume rendering
  pathtracer/ path tracer: SAH bounding volume hierarchy, compute-shader integrator,
             materials, environments and HDR images, à-trous denoiser
  app/       the mergen3d binary: window, egui UI, tabs, phases, edit mode and gizmo,
             projects and native structure records, image export, volume arithmetic and
             integrals, transfer functions, plots (screen, SVG, PDF, PNG), benchmarks,
             the command table, shortcuts and settings;
             its icon, drawn by code (build.rs writes the exe's .ico on Windows)
docs/images/       reference renders and window screenshots
tests/corpus/cod/  300 CIF files from the Crystallography Open Database, with spglib results
tools/             corpus download, spglib, pymatgen, phonopy, ASE and cclib reference scripts,
                   the release's exe tool (Python)
```

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check licenses bans sources
```

Releases: pushing a tag such as `v0.4.0` makes GitHub Actions build the Windows zip, try
both programs in a clean folder and attach the zip to a draft release
([release.yml](.github/workflows/release.yml)), which is published after the zip has been
tried by hand. `tools/winexe.py` makes `mergen3d.exe` from `mergen3d-cli.exe` (it sets the
exe's subsystem) and checks that neither needs the Visual C++ runtime.

The corpus tests (`crates/io/tests/corpus.rs`) read every file in `tests/corpus/cod`, write
and read each structure in every format, and compare the detected symmetry with spglib's
answers stored in `tests/corpus/cod/spglib-reference.json`. Python and spglib are needed only
to regenerate that file; [tests/corpus/cod/README.md](tests/corpus/cod/README.md) explains how.

The diffraction tests (`crates/analysis/tests/pymatgen.rs`) compare powder patterns with
pymatgen's, stored in `crates/analysis/tests/pymatgen/*.ref` next to the atoms they were made
from (`*.cell`). pymatgen is needed only to regenerate them with
`tools/diffraction_reference.py`; the test file's header shows how. In the same way,
`crates/analysis/tests/bond_valence.rs` and `wulff.rs` compare bond-valence sums, oxidation
states and Wulff shapes with pymatgen's (`tools/bond_valence_reference.py`,
`tools/wulff_reference.py`), and `crates/io/tests/phonopy.rs` compares modulated
supercells with phonopy's, from files phonopy wrote (`tools/phonopy_reference.py`).

The readers of program outputs and inputs are tested on short samples written for the tests
(`crates/io/tests/outputs.rs`, `input.rs`). `tools/fetch_dft_files.py` downloads 60 real
files (17 MB) from the test sets of pymatgen, aiida-quantumespresso, NOMAD and cclib into
`tests/corpus/dft`, which git ignores: they are not part of this repository, and the tests
that read them (`crates/io/tests/calculation.rs`) pass over a missing folder.
`tools/compare_calculations.py` compares every step, force and mode of those files with what
ASE and cclib read, `tools/compare_inputs.py` the input files with ASE.

The GPU tests (`crates/render/tests/headless.rs`) draw real frames and check their pixels:
picking, selection rings, labels hidden behind atoms, isosurfaces against the CPU
reference, slice colors, contours, volume rendering and blending. `crates/pathtracer/tests/gpu.rs`
checks the path tracer: white objects of every material vanish in a white surrounding
(energy is kept), shapes cover their outlines, and denoising cuts a 4-sample image's error
against a 256-sample one by more than 40 %.
They skip when no adapter exists,
unless `MERGEN3D_REQUIRE_GPU=1` is set.
Use a software adapter with `WGPU_BACKEND=dx12 WGPU_ADAPTER_NAME="Microsoft Basic Render Driver"`
on Windows (WARP) or `WGPU_BACKEND=vulkan WGPU_ADAPTER_NAME=llvmpipe` on Linux (lavapipe).

## Roadmap

What comes next, in this order ([PLAN.md](PLAN.md) has the details and the decisions):

1. **Phonons:** density of states, band structure and thermodynamics from phonopy's files
   (its scope is still open).
2. **Phase 10, v1.0:** a user guide and an example gallery; a ready-made Linux package (put
   off in v0.3) and full installers if wanted. The command palette, shortcuts and
   preferences are done.

Bader charges, a symmetry panel with adjustable tolerances, molecular orbitals computed on
the GPU, IR and Raman spectra, a molecule builder and Goodsell, line-art and sketch looks are
optional and come only on request.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at
your option.
