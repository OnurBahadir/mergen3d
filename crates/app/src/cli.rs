//! Command-line options.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mergen3d_analysis::dynamics::{Directions, Start};
use mergen3d_analysis::profile::{Shape, Width};
use mergen3d_analysis::wulff::{EnergyUnit, SurfaceEnergy, parse_energies};
use mergen3d_analysis::{Anode, RdfSettings};
use mergen3d_core::demo::Cells;
use mergen3d_core::interface::{InterfaceSpec, MatchOptions, StrainOn};
use mergen3d_core::surface::{self, SlabSpec, Thickness};
use mergen3d_core::{ColorScheme, Element};
use mergen3d_render::{Lighting, PASTEL, Stylize};

use crate::diffraction::Source;
use crate::export::{ExportOptions, ImageFormat, MAX_SIDE};
use crate::isosurfaces::Gradient;
use crate::playback::{FPS_RANGE, MAX_BETWEEN, MAX_TRAIL_LENGTH, PlaybackSettings, Repeat};
use crate::plot::PlotFormat;
use crate::scene::AtomStyle;
use crate::ui::render::RenderOptions;
use crate::ui::{Amount, LabelMode};
use crate::video::{
    FPS_RANGE as VIDEO_FPS, MAX_SIDE as VIDEO_MAX_SIDE, VideoFormat, VideoSettings,
};
use mergen3d_pathtracer::{EnvImage, Environment};

pub const USAGE: &str = "\
MERGEN3D - Molecular & Electronic Rendering Graphics Engine

USAGE:
    mergen3d [OPTIONS] [FILE...]

ARGS:
    <FILE>                Structure file to open (CIF, POSCAR/CHGCAR/LOCPOT/ELFCAR, XYZ/extXYZ,
                          PDB, MOL/SDF, XSF, cube, LAMMPS data, optionally .gz/.xz/.bz2/.zst),
                          a trajectory (XDATCAR, LAMMPS dump, multi-frame XYZ/extXYZ, ASE
                          .traj), a folder of NEB images 00, 01, …, the output file of VASP
                          (OUTCAR, vasprun.xml), Quantum ESPRESSO, CASTEP, FHI-aims, Gaussian
                          or ORCA, or an input file of the last five; without it the window
                          starts empty.
                          Further files open in tabs of their own; options apply to the first

OPTIONS:
    --demo                Start with the generated SrTiO3 demo supercell (5 atoms per cell)
                          instead of an empty window
    --supercell <N|AxBxC> N x N x N cells, or A x B x C cells along a, b and c: a supercell
                          of the opened structure, or without a file the demo at this size
                          (implies --demo) [default: 12]
    --size <WxH>          Initial window size in logical pixels [default: as the window was
                          closed, 1600x900 at first]
    --settings <FILE>     Keep the settings (recent files, shortcuts, window, look of new
                          structures) in this file instead of the usual one; made if missing
    --no-settings         Read and keep no settings in this run. --offscreen, --video and
                          --benchmark never do, and options given here win over settings
    --no-vsync            Present without waiting for vertical sync
    --benchmark <FRAMES>  Render FRAMES frames with a turning camera, print timings, exit
    --screenshot <PATH>   After --benchmark, save the 3D view as a PNG file
    --offscreen <WxH>     Benchmark without a window, rendering at WxH pixels; with
                          --screenshot, the still image after the benchmark is saved
    --lighting <MODE>     realistic, classic, stylized (toon) or pastel [default: realistic]
    --pastel <F>          How far pastel colors are lightened toward white, 0 to 1
                          [default: 0.5]
    --style <STYLE>       ball (ball & stick), space (space filling), poly (polyhedral),
                          wire or stick [default: ball]
    --zoom <FACTOR>       Start closer (> 1) or farther (< 1) than the framed view
    --background <RRGGBB> 3D view background as a hex color, e.g. ffffff
    --select <LABEL>      Select the atoms of a site label, e.g. Ti1
    --tab <NAME>          Bring a panel to the front: output, atoms, summary, symmetry,
                          map, diffraction, analysis, modes, calculation or log
    --filter <QUERY>      Filter the Atoms table, e.g. 'O z>0.5'
    --phase <FILE[@X,Y,Z][:STYLE]>
                          Draw the first structure of FILE over the first file's, its origin
                          at fractional X,Y,Z of that cell [default: 0,0,0], in STYLE
                          [default: --style]; may be repeated, e.g. b.cif@0.5,0,0:space
    --labels <MODE>       off, selected or all [default: off]
    --boundary <LO:HI>    Draw fractional coordinates LO to HI along a, b and c, e.g. -1:2
                          [default: 0:1]
    --colors <SCHEME>     Element colors: jmol or rasmol [default: jmol]
    --plane <H,K,L[:AT]>  Draw the lattice plane (h k l), AT spacings from the origin
                          [default AT: 1]; may be repeated, e.g. --plane 1,1,1:1.5
    --hbonds              Draw hydrogen bonds
    --ellipsoids <PCT>    Draw displacement ellipsoids at PCT % probability, e.g. 50
    --measure <I,J[,K[,L]]>
                          Measure between drawn spheres (0-based indices): a distance, an
                          angle at J, or a dihedral angle; may be repeated
    --along <U,V,W>       View along the lattice direction [u v w] (of the cell after the
                          edits below; a slab's c is its normal)
    --normal <H,K,L>      View along the normal of the lattice plane (h k l)
    --vectors <COL[:S]>   Draw the per-atom vectors of a column as arrows: moments (magnetic
                          CIF, output files), forces (extended XYZ, output files) or another
                          column's name; S is the
                          arrow length in Å per unit [default: the longest is 1.5 Å, or
                          3 Å for moments, which are centered on their atoms]
    --isosurface <L[,L...]>
                          Isosurface levels of the file's volumetric data, in its unit; for
                          signed data, |levels| of a positive and a negative lobe
                          [default: one level chosen from the values]
    --iso-field <NAME>    Field to draw isosurfaces of: total, magnetization, up or down
                          (spin channels), or another field's name [default: the first]
    --iso-opacity <A>     Isosurface opacity, 0 to 1 [default: 0.6]
    --no-isosurfaces      Do not draw isosurfaces
    --color-by <SOURCE>   Color isosurfaces by a field of the same data (e.g. magnetization)
                          or by another file's data over the same box (e.g. LOCPOT)
    --color-scale <NAME>  diverging, spectrum, heat, gray or viridis [default: diverging]
    --color-range <LO:HI> Values at the color scale's ends [default: those on the surfaces]
    --slice <H,K,L[:AT]>  Slice the volumetric data along the lattice plane (h k l), AT
                          spacings from the origin [default: the middle of the boundary];
                          may be repeated, e.g. --slice 1,1,0:1
    --slice-atoms <I,J,K> Slice through three atoms, numbered from 1 as in the Atoms table;
                          its map runs from I to J; may be repeated
    --slice-field <NAME>  Field slices show [default: the isosurfaces' field]
    --slice-scale <NAME>  diverging, spectrum, heat, gray or viridis [default: chosen
                          from the values]
    --slice-range <LO:HI> Values at the slices' color scale ends [default: those on each]
    --slice-log           Color slices on a logarithmic scale (--slice-linear: a linear one)
                          [default: logarithmic for densities spanning decades]
    --contours <N>        Contour lines on slices, 0 for none [default: 8]
    --slice-opacity <A>   Slice opacity, 0 to 1 [default: 1]
    --map-image <PATH>    Save the first slice's 2D map as a PNG image at start
    --volume              Draw the volumetric data by volume rendering: a glowing cloud whose
                          colors and opacity follow a transfer function over its values
    --volume-field <NAME> Field volume rendering draws (as --iso-field) [default: the first]
    --volume-range <LO:HI>
                          Values at the transfer function's ends [default: from the values]
    --volume-log          A logarithmic scale for volume rendering (--volume-linear: a linear
                          one) [default: logarithmic for densities spanning decades]
    --volume-colors <NAME>
                          diverging, spectrum, heat, gray or viridis [default: from the values]
    --volume-opacity <SHAPE>
                          The opacity curve: ramp, valley (signed values), band or flat
                          [default: from the values]
    --volume-density <D>  How dense the volume looks, 0 to 1 [default: 0.5]
    --formula <NAME=EXPR> Add a field to the volumetric data made by a formula over operands
                          A, B, C... (+ - * / ^, abs, sqrt, exp, log, log10, min, max) and
                          draw it, e.g. diff=A-B-C; may be repeated, later formulas may use
                          earlier fields
    --operand <L=FILE[:FIELD]>
                          Letter L of the formulas: FIELD of FILE (another file over the
                          same box), or of the open data if FILE is . [default: A is the
                          open data's first field; FIELD: the file's first]; may be repeated
    --integrate <cell|X,Y,Z[:R]>
                          Sum the volumetric data's fields over a sphere around every atom
                          (cell) or around a point in fractional coordinates of the box, of
                          radius R Å [default: 1]; prints the table with --offscreen
    --radii <EL=R[,EL=R...]>
                          Sphere radii in Å per element for --integrate cell
                          [default: covalent radii]
    --diffraction <BEAM>  Beam of the powder pattern: an anode's Kα (cu, mo, co, fe, cr or ag),
                          xray:λ or neutron:λ with λ in Å, e.g. neutron:1.54 [default: cu]
    --no-alpha2           Leave out the anode's Kα2 line [default: Kα2 at half intensity]
    --two-theta <LO:HI>   2θ range of the powder pattern in degrees [default: 5:90]
    --no-thermal          Leave out the sites' thermal factors (U_iso, B_iso, U_aniso)
    --fwhm <DEG>          Constant peak width (full width at half maximum) [default: 0.1]
    --caglioti <U,V,W>    Peak width by Caglioti, H² = U tan²θ + V tanθ + W (degrees²)
    --eta <η>             Lorentzian fraction of the pseudo-Voigt peaks, 0 to 1 [default: 0.5]
    --step <DEG>          Step of the broadened pattern in degrees [default: 0.01]
    --measured <FILE>     A measured pattern (xy, xye or csv: 2θ and intensity) drawn over the
                          calculated one, also in the Diffraction panel
    --peaks <PATH>        Save the powder pattern's peak table (2θ, d, hkl, multiplicity, |F|,
                          intensity) as CSV, of the first structure after the edits above
    --pattern <PATH>      Save the broadened powder pattern (2θ, intensity) as CSV
    --powder-plot <PATH>  Save the powder pattern's plot as SVG, PDF or PNG (by the name)
    --spots <PATH>        Save the electron diffraction spots of the zone axis as CSV
    --saed-plot <PATH>    Save the electron diffraction pattern as SVG, PDF or PNG
    --zone <U,V,W>        Zone axis of the electron diffraction pattern [default: 0,0,1]
    --voltage <KV>        Accelerating voltage in kV [default: 200]
    --camera-length <MM>  Camera length in mm [default: 1000]
    --g-max <1/Å>         Reach of the electron diffraction pattern in Å⁻¹ [default: 1.5]
    --sites <PATH>        Save the site table (neighbours, bond lengths, bond-valence sum,
                          oxidation state, polyhedron distortion) as CSV
    --gga                 The structure was relaxed with GGA: estimate oxidation states with
                          distances × 1.015
    --rdf <PATH>          Save the radial distributions (total, partials, running
                          coordination numbers) as CSV
    --rdf-plot <PATH>     Save the radial distribution plot as SVG, PDF or PNG
    --rdf-max <Å>         Range of the radial distributions [default: 10]
    --rdf-step <Å>        Their grid spacing [default: 0.02]
    --rdf-sigma <Å>       Their Gaussian smoothing, 0 for none [default: 0.05]
    --rdf-pairs <A-B,...> Partials the plot shows, e.g. Ti-O,O-O [default: all, up to six]
    --rdf-n               Plot the running coordination numbers n(r) instead of g(r)
    --wulff <FAMILIES>    Face families and surface energies of the crystal shape: a file
                          (h k l energy per line) or h,k,l,energy/h,k,l,energy…, e.g.
                          1,0,0,1.2/1,1,1,0.9
    --wulff-unit <UNIT>   j (J/m²) or ev (eV/Å²) [default: j, or the file's]
    --wulff-plot <PATH>   Save the crystal shape as SVG, PDF or PNG
    --wulff-table <PATH>  Save the families' areas and the shape's measures as CSV
    --md <PATH>           Save a trajectory's energies, temperature, bond lengths and the
                          distances and angles of --measure against time as CSV
    --md-plot <PATH>      Save the same curves as SVG, PDF or PNG
    --md-range <FROM:TO>  Times the averages, displacements and mean distribution are taken
                          over, in ps (steps or frames when the time step is not known;
                          see --dt) [default: the whole run]
    --msd <PATH>          Save the mean squared displacement per element as CSV, with the
                          diffusion coefficients
    --msd-plot <PATH>     Save its plot as SVG, PDF or PNG
    --msd-directions <D>  space, plane (of a and b) or normal (to it) [default: space]
    --msd-start <S>       every (averaged over all starting frames) or first [default: every]
    --md-rdf <PATH>       Save the radial distributions averaged over the run as CSV, set by
                          the --rdf options [default smoothing: 0.02]
    --md-rdf-plot <PATH>  Save their plot as SVG, PDF or PNG
    --steps <PATH>        Save the steps of a program's output file as CSV: energy, largest
                          force, pressure, moment and SCF iterations
    --steps-plot <PATH>   Save the energy and the largest force of each step as SVG, PDF or
                          PNG
    --show <WINDOW>       Open a window at start: properties, atoms, bond-style, boundary,
                          bonds, polyhedra, planes, vectors, isosurfaces, slices,
                          arithmetic, integrals, volume, measurements, orientation, phase
                          (the first --phase), export, render, elements (the periodic
                          table of edit mode's Add tool), data (Structure Data), new (New
                          Structure), transform (Transform), preferences, shortcuts (their
                          page of the Preferences) or palette (the command palette); may be
                          repeated
    --edit                Start in edit mode
    --move <DX,DY,DZ>     Move the selected atoms (--select) by DX,DY,DZ Å; may be repeated
    --turn <DEG:AXIS>     Turn the selected atoms by DEG degrees about x, y, z, a, b or c
                          through their middle; these edits may be repeated and are made
                          in order
    --element <EL>        Make the selected atoms element EL
    --delete              Delete the selected atoms
    --add <EL@X,Y,Z>      Add an atom of element EL at fractional X,Y,Z (Å for a molecule);
                          the new atoms become the selection
    --cell <A,B,C,ALPHA,BETA,GAMMA>
                          Give the crystal this cell (Å and degrees), its atoms keeping
                          their fractional coordinates
    --space-group <G>     Give the crystal space group G, a number or a symbol (14, P21/c,
                          Fd-3m:1); its atoms are made again from its sites
    --fix <AXES>          Fix the selected atoms along AXES (xyz, z, …) and free them along
                          the others, or free them with none (selective dynamics)
    --transform <MATRIX>  Change the crystal's cell: rows a′/b′/c′ in terms of a, b, c, e.g.
                          1,-1,0/1,1,0/0,0,1 (fractions such as 1/2 allowed); the result is P1
    --origin <X,Y,Z>      Origin of the --transform before it, in fractions of a, b, c
    --reduce <CELL>       Make the niggli, primitive or conventional cell (the standard
                          cells keep the space group found)
    --strain <EA,EB,EC>   Lengthen a, b and c by these percentages, angles kept
    --strain-tensor <XX,YY,ZZ,YZ,XZ,XY>
                          Strain the cell by a Cartesian tensor, in percent
    --substitute <FROM:TO:N>
                          Change N atoms (or N%) of element or site FROM, or of the
                          selected atoms with FROM = selection, to element TO
    --vacancy <FROM:N>    Remove N atoms (or N%) of FROM, leaving vacancies
    --spread              Doping picks atoms as far apart as possible [default: at random]
    --seed <N>            Seed of the doping's choice [default: 1]
    --sort-atoms          Put the atoms in one group per element (one POSCAR block each),
                          dopants last
    --slab <HKL>          Cut the crystal into a slab along plane HKL of its cell: 1,1,0,
                          110, 1-10, or h,k,i,l; prints the terminations; the result is P1
    --layers <N>          Layers (oriented cells) of the --slab before it [default: 4]
    --thickness <Å>       At least this thick instead (whole layers)
    --termination <N>     Termination N of those printed [default: the first with matching
                          faces]
    --same-faces          Trim planes off the slab's top until it matches the bottom
    --at-bottom           Put the slab at the bottom of the cell [default: centred]
    --fix-bottom <N>      Fix the atoms of the slab's N bottom layers (selective dynamics)
    --vacuum <Å>          Vacuum of the --slab or --interface before it [default: 15]
    --interface <FILM>    Stack the crystal of file FILM (a slab, its face the a–b plane)
                          on this one (also a slab), in matched supercells; prints the
                          matches found
    --interface-match <N> Use match N of those printed [default: 1, the smallest]
    --interface-gap <Å>   From the top substrate atom to the bottom film atom [default: 2.5]
    --interface-strain <SIDE>
                          film, substrate or both take the strain [default: film]
    --max-area <Å²>       Largest matched substrate cell [default: 400]
    --match-tolerance <%> Largest length mismatch of a match [default: 3]
    --adsorb <MOL[@SITE[:N]]>
                          Put molecule MOL (H, O, OH, CO, H2O, … or a structure file,
                          binding through its first atom) on the N-th class of SITE sites
                          (top, bridge, hollow, fcc, hcp) of the slab's top face; prints
                          the classes [default: the first class]
    --adsorb-height <Å>   Height of the binding atom above the site [default: from the
                          covalent radii]
    --adsorb-turn <DEG>   Turn the molecule about the surface normal
    --select-below <Å>    Select the atoms lower than this height along the normal of the
                          a–b plane (z for a molecule), e.g. before --fix xyz
    --new <KIND>          Start with an empty crystal (a 5 Å cube in P1) or molecule
                          instead of a file, in edit mode; build it with the edits above
    --no-symmetry         Edits reduce a crystal to P1 and move atoms alone (by default
                          equivalent atoms follow, keeping the space group)
    --save-structure <PATH>
                          Save the first structure, after the edits above, as CIF, POSCAR,
                          XYZ, PDB, SDF or XSF (by the name) once the window opens
    --save-project <PATH> Save the first tab, as set up by the other options, as a project
                          (.mergen) once the window opens
    --frame <N>           Show frame N of the trajectory (from 1) [default: 1, or the last
                          step of a program's output file]
    --play                Start playing the trajectory
    --fps <N>             Frames shown per second [default: 10]
    --repeat <MODE>       loop, once or bounce [default: loop]
    --between <N>         Steps drawn between neighbouring frames, 0 to 9 [default: 0]
    --dt <FS>             Femtoseconds per step of the run (per frame if the file numbers
                          none), for the time shown [default: the time step of ASE's
                          molecular dynamics in a .traj, else none]
    --unwrap              Atoms follow continuous paths out of the cell
    --keep-bonds          Keep the first frame's bonds and drawing; later frames only move
                          the atoms (fast, for solids) [default: bonds found every frame]
    --mode <Q:BAND>       Show band BAND at q-point Q (both from 1, as the MODES panel
                          numbers them) of a phonopy band.yaml, mesh.yaml or qpoints.yaml
                          moving, one period looping in the supercell q needs; the modes of a
                          program's output file are all at point 1, e.g. 1:7
    --mode-amplitude <Å>  Largest displacement of any atom [default: 0.5]
    --mode-phase <DEG>    Phase of the mode's largest component [default: 0]
    --mode-frames <N>     Frames of one period, 4 to 600 [default: 30]
    --mode-supercell <AxBxC>
                          Repeat the smallest supercell q fits this many times [default: 1x1x1]
    --trail <N>           Draw trails of the selected atoms over the last N frames
    --lammps-types <T=EL[,T=EL...]>
                          Elements of LAMMPS atom types, e.g. 1=Ti,2=O [default: the file's
                          element column, else the masses of a data file next to it]
    --window-shot <PATH>  After --benchmark, save the whole window (panels included) as PNG
    --image <PATH>        With --offscreen, render the final view as an image file, in
                          tiles up to 16384 pixels a side: PNG, TIFF or EXR by its name;
                          SVG or PDF draw the scene as shapes and text
    --image-size <WxH>    Size of --image [default: the --offscreen size]
    --image-format <FMT>  png8, png16, tiff16, exr, svg or pdf [default: from the file name]
    --transparent         Give --image a transparent background
    --dpi <N>             Pixels per inch stored in --image; the page size of SVG and PDF
                          [default: 300]
    --render              Path trace: the 3D view (RENDER on), or --image with --offscreen
    --samples <N>         Samples per pixel of a path traced --image, 1 to 16384 [default: 256]
    --bounces <N>         Surfaces a path bounces off, 1 to 32 [default: 6]
    --environment <E>     Light of path tracing: studio, sky, gradient, or an .hdr/.exr file
                          of surroundings [default: studio]
    --no-denoise          Keep the path traced image's noise
    --aperture <Å>        Depth of field: the lens radius in Å (perspective views)
    --focus <Å>           Distance in focus from the eye [default: the camera target]
    --video <PATH>        With --offscreen, render the trajectory's frames (or, without one,
                          a turntable) as a video: .mp4 (AV1), .gif or .png (numbered frames)
    --video-codec <C>     av1, or h264 through ffmpeg on the path [default: av1]
    --video-size <WxH>    Size of --video [default: the --offscreen size]
    --video-fps <N>       Frames per second of --video, 1 to 120 [default: 30]
    --video-quality <N>   0 to 100; higher is a better picture in a larger file [default: 70]
    --video-length <N>    Frames of a video without a trajectory [default: 120]
    --frames <F:L:N>      Frames of --video or --save-trajectory, from 1: first, last and
                          every N-th, e.g. 10:500:5 or ::2 [default: every frame]
    --turntable <DEG>     Turn the view this many degrees around the vertical over --video
    --time-label          Write the frame, time (with --dt), step and energy into the video's
                          corner
    --save-trajectory <PATH>
                          Save the trajectory's frames (--frames, --unwrap) as XDATCAR,
                          extended XYZ (.extxyz), LAMMPS dump (.lammpstrj) or ASE trajectory
                          (.traj) by the name, then exit without opening a window
    -h, --help            Print this help
";

/// Most demo cells along one axis: at most 5 * 120^3 = 8.64 M atoms (173 MB on the GPU).
pub const MAX_SUPERCELL: u32 = 120;

/// Path tracing from the command line.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderArgs {
    pub on: bool,
    pub samples: Option<u32>,
    pub bounces: Option<u32>,
    /// `studio`, `sky`, `gradient` or a file.
    pub environment: Option<String>,
    pub denoise: bool,
    pub aperture: Option<f32>,
    pub focus: Option<f32>,
}

impl Default for RenderArgs {
    fn default() -> Self {
        Self {
            on: false,
            samples: None,
            bounces: None,
            environment: None,
            denoise: true,
            aperture: None,
            focus: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Args {
    /// A structure file to open.
    pub open: Option<PathBuf>,
    /// Further files, each opened in a tab of its own (the first stays
    /// shown).
    pub more: Vec<PathBuf>,
    /// Demo unit cells along a, b and c.
    pub supercell: Cells,
    /// Start with the demo supercell instead of an empty window.
    pub demo: bool,
    pub window_size: (u32, u32),
    /// The settings file, instead of the usual one.
    pub settings: Option<PathBuf>,
    pub no_settings: bool,
    /// Of [`OVER_SETTINGS`], the options given.
    given: Vec<&'static str>,
    pub vsync: bool,
    pub benchmark_frames: Option<u32>,
    pub screenshot: Option<PathBuf>,
    pub offscreen: Option<(u32, u32)>,
    pub lighting: Lighting,
    /// The look of stylized lighting, and pastel's lightening.
    pub stylize: Stylize,
    pub pastel: f32,
    pub style: AtomStyle,
    pub zoom: f32,
    pub background: Option<[u8; 3]>,
    /// Site label whose atoms start selected.
    pub select: Option<String>,
    /// Panel brought to the front, one of [`TABS`].
    pub tab: Option<String>,
    /// Filter of the Atoms table.
    pub filter: Option<String>,
    /// Structures drawn over the first: file, origin (fractional
    /// coordinates of its cell) and style, if not the first's.
    pub phases: Vec<PhaseArg>,
    /// Save the first tab as this project file at start.
    pub save_project: Option<PathBuf>,
    pub labels: LabelMode,
    /// Fractional range drawn along every axis.
    pub boundary: Option<(f64, f64)>,
    pub colors: ColorScheme,
    /// Windows opened at start, by `--show` name.
    pub show: Vec<String>,
    pub window_shot: Option<PathBuf>,
    /// Lattice planes: (h k l) and offset in spacings.
    pub planes: Vec<([i32; 3], f64)>,
    pub hydrogen_bonds: bool,
    /// Displacement ellipsoids at this probability (0 to 1).
    pub ellipsoids: Option<f32>,
    /// Arrows of a per-atom vector column, and their scale (Å per unit).
    pub vectors: Option<(String, Option<f64>)>,
    /// Measurements between drawn spheres: 2, 3 or 4 indices each.
    pub measure: Vec<Vec<u32>>,
    /// View along a lattice direction or onto a lattice plane.
    pub view: Option<ViewDirection>,
    /// After an offscreen run, the view rendered as this image file.
    pub image: Option<PathBuf>,
    /// The image's size (default: the offscreen size) and format (default:
    /// from the file name).
    pub image_size: Option<(u32, u32)>,
    pub image_format: Option<ImageFormat>,
    pub transparent: bool,
    pub dpi: f32,
    pub render: RenderArgs,
    pub isosurfaces: IsoArgs,
    pub slices: SliceArgs,
    pub arithmetic: ArithArgs,
    pub integrals: IntegrateArgs,
    pub volume: VolumeArgs,
    pub diffraction: DiffractionArgs,
    pub analysis: AnalysisArgs,
    /// Start with an empty structure instead of a file: a crystal (a 5 Å
    /// cube in P1) if true, else a molecule.
    pub new: Option<bool>,
    /// Start in edit mode.
    pub edit: bool,
    /// Moves and turns of the selected atoms, in order.
    pub edits: Vec<EditArg>,
    /// Edits keep the space group.
    pub keep_symmetry: bool,
    /// Save the first structure here once the window opens.
    pub save_structure: Option<PathBuf>,
    /// Doping picks atoms spread apart, not at random.
    pub spread: bool,
    /// Seed of the doping's choice.
    pub seed: u64,
    /// How a trajectory opened at start plays.
    pub playback: PlaybackArgs,
    /// Elements of LAMMPS atom types 1, 2, …
    pub lammps_types: Vec<Element>,
    /// A video, and a trajectory saved, from the command line.
    pub video: VideoArgs,
    /// The vibrational mode of a phonopy file shown at start.
    pub mode: ModeArgs,
}

/// A vibrational mode picked on the command line, and how it is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeArgs {
    pub key: Option<crate::modes::ModeKey>,
    pub settings: crate::modes::ModeSettings,
}

/// A video rendered without a window, and a trajectory saved.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoArgs {
    pub path: Option<PathBuf>,
    pub h264: bool,
    pub size: Option<(u32, u32)>,
    pub fps: u32,
    pub quality: u8,
    /// Frames of a video without a trajectory.
    pub length: usize,
    /// Frames from 1: the first, the last (none: the last) and every how
    /// many.
    pub frames: (usize, Option<usize>, usize),
    /// Degrees turned over the video.
    pub turntable: f32,
    pub time_label: bool,
    pub save_trajectory: Option<PathBuf>,
}

impl Default for VideoArgs {
    fn default() -> Self {
        Self {
            path: None,
            h264: false,
            size: None,
            fps: 30,
            quality: 70,
            length: 120,
            frames: (1, None, 1),
            turntable: 0.0,
            time_label: false,
            save_trajectory: None,
        }
    }
}

impl VideoArgs {
    /// The video asked for, `size` pixels unless `--video-size` says
    /// otherwise.
    pub fn settings(&self, size: (u32, u32)) -> Option<(PathBuf, VideoSettings)> {
        let path = self.path.clone()?;
        let mut format = VideoFormat::from_path(&path)?;
        if self.h264 {
            format = VideoFormat::H264;
        }
        let (width, height) = self.size.unwrap_or(size);
        let (first, last, every) = self.frames;
        let settings = VideoSettings {
            format,
            width,
            height,
            fps: self.fps,
            quality: self.quality,
            first,
            last: last.unwrap_or(usize::MAX),
            every,
            time_label: self.time_label,
            marks: false,
        };
        Some((path, settings.fitted()))
    }

    /// The frames `--frames` takes for saving, as the Save Trajectory
    /// window would.
    pub fn saved(&self, unwrap: bool) -> crate::ui::TrajectorySave {
        let (first, last, every) = self.frames;
        crate::ui::TrajectorySave {
            format: crate::playback::TrajectoryOut::Xdatcar,
            first,
            last: last.unwrap_or(usize::MAX),
            every,
            unwrap,
            progress: None,
        }
    }
}

/// Trajectory options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackArgs {
    pub settings: PlaybackSettings,
    /// Frame shown at start, from 0.
    pub frame: Option<usize>,
    pub play: bool,
}

/// Diffraction options: the Diffraction panel's settings, and the files
/// written from the first structure after the edits.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffractionArgs {
    pub inputs: crate::diffraction::Inputs,
    pub shape: Shape,
    /// Step of the broadened curve, degrees of 2θ.
    pub step: f64,
    /// A measured pattern drawn over the calculated one.
    pub measured: Option<PathBuf>,
    pub peaks: Option<PathBuf>,
    pub pattern: Option<PathBuf>,
    pub powder_plot: Option<PathBuf>,
    pub spots: Option<PathBuf>,
    pub saed_plot: Option<PathBuf>,
}

impl Default for DiffractionArgs {
    fn default() -> Self {
        Self {
            inputs: crate::diffraction::Inputs::default(),
            shape: Shape::default(),
            step: crate::diffraction::STEP,
            measured: None,
            peaks: None,
            pattern: None,
            powder_plot: None,
            spots: None,
            saed_plot: None,
        }
    }
}

impl DiffractionArgs {
    /// True if a powder file is asked for.
    pub fn writes_powder(&self) -> bool {
        self.peaks.is_some() || self.pattern.is_some() || self.powder_plot.is_some()
    }

    /// True if an electron diffraction file is asked for.
    pub fn writes_electron(&self) -> bool {
        self.spots.is_some() || self.saed_plot.is_some()
    }
}

/// Analysis options: the Analysis panel's settings, and the files written
/// from the first structure after the edits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnalysisArgs {
    pub sites: Option<PathBuf>,
    pub gga: bool,
    pub rdf: Option<PathBuf>,
    pub rdf_plot: Option<PathBuf>,
    pub rdf_settings: RdfSettings,
    /// Partials the plot shows; empty for the panel's choice.
    pub rdf_pairs: Vec<(Element, Element)>,
    pub rdf_running: bool,
    pub wulff: Vec<SurfaceEnergy>,
    /// The unit of `wulff`'s energies.
    pub wulff_unit: Option<EnergyUnit>,
    pub wulff_plot: Option<PathBuf>,
    pub wulff_table: Option<PathBuf>,
    /// The curves of a trajectory against time.
    pub md: Option<PathBuf>,
    pub md_plot: Option<PathBuf>,
    /// The times averages are over: ps, or steps or frames when the time
    /// step is not known.
    pub md_range: Option<[f64; 2]>,
    pub msd: Option<PathBuf>,
    pub msd_plot: Option<PathBuf>,
    pub msd_directions: Option<Directions>,
    pub msd_start: Option<Start>,
    pub md_rdf: Option<PathBuf>,
    pub md_rdf_plot: Option<PathBuf>,
    /// The steps of a program's output file.
    pub steps: Option<PathBuf>,
    pub steps_plot: Option<PathBuf>,
}

impl AnalysisArgs {
    /// The view the options are about: the run's, the shape's, the
    /// distributions' or the sites', in that order.
    pub fn view(&self) -> Option<crate::analysis::View> {
        use crate::analysis::View;
        if self.writes_md()
            || self.md_range.is_some()
            || self.msd_directions.is_some()
            || self.msd_start.is_some()
        {
            Some(View::Md)
        } else if !self.wulff.is_empty() || self.wulff_plot.is_some() || self.wulff_table.is_some()
        {
            Some(View::Wulff)
        } else if self.rdf.is_some()
            || self.rdf_plot.is_some()
            || !self.rdf_pairs.is_empty()
            || self.rdf_running
            || self.rdf_settings != RdfSettings::default()
        {
            Some(View::Rdf)
        } else if self.sites.is_some() || self.gga {
            Some(View::Sites)
        } else {
            None
        }
    }

    pub fn writes(&self) -> bool {
        self.sites.is_some()
            || self.rdf.is_some()
            || self.rdf_plot.is_some()
            || self.wulff_plot.is_some()
            || self.wulff_table.is_some()
    }

    /// Whether files of a calculation's steps are asked for.
    pub fn writes_steps(&self) -> bool {
        self.steps.is_some() || self.steps_plot.is_some()
    }

    /// Whether files of a trajectory's run are asked for.
    pub fn writes_md(&self) -> bool {
        [&self.md, &self.md_plot, &self.msd, &self.msd_plot, &self.md_rdf, &self.md_rdf_plot]
            .iter()
            .any(|path| path.is_some())
    }
}

/// Volume rendering options; any of them turns it on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VolumeArgs {
    pub show: bool,
    pub field: Option<String>,
    pub range: Option<(f32, f32)>,
    pub logarithmic: Option<bool>,
    pub gradient: Option<Gradient>,
    pub shape: Option<crate::volume_render::OpacityShape>,
    pub density: Option<f32>,
}

/// Volume arithmetic options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArithArgs {
    /// Fields to make, in order: name and formula.
    pub formulas: Vec<(String, String)>,
    /// Letters of the formulas: a file (`None`: the open data) and a field
    /// of it (`None`: the first).
    pub operands: Vec<(char, Option<PathBuf>, Option<String>)>,
}

/// What `--integrate` sums over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IntegrateOver {
    /// A sphere around every atom.
    Atoms,
    /// A sphere around a point in fractional coordinates of the box, of a
    /// radius in Å.
    Point([f64; 3], Option<f64>),
}

/// Sphere integral options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IntegrateArgs {
    pub over: Option<IntegrateOver>,
    /// Sphere radius per element, Å.
    pub radii: Vec<(mergen3d_core::Element, f64)>,
}

/// Isosurface options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IsoArgs {
    pub levels: Vec<f32>,
    pub field: Option<String>,
    pub opacity: Option<f32>,
    pub hide: bool,
    /// A field's name or another file.
    pub color_by: Option<String>,
    pub gradient: Option<Gradient>,
    pub color_range: Option<(f32, f32)>,
}

/// Slice options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SliceArgs {
    /// Lattice planes (h k l), and where (`None`: the middle of the
    /// boundary), in spacings from the origin.
    pub planes: Vec<([i32; 3], Option<f64>)>,
    /// Planes through three atoms, numbered from 1.
    pub atoms: Vec<[usize; 3]>,
    pub field: Option<String>,
    pub gradient: Option<Gradient>,
    pub range: Option<(f32, f32)>,
    pub logarithmic: Option<bool>,
    pub contours: Option<u32>,
    pub opacity: Option<f32>,
    /// The first slice's map, saved as a PNG image.
    pub map_image: Option<PathBuf>,
}

/// A lattice direction to look along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewDirection {
    /// [u v w]: along u a + v b + w c.
    Along([i32; 3]),
    /// (h k l): along the plane's normal.
    Normal([i32; 3]),
}

impl Args {
    /// The image `--image` asks for, `size` pixels unless `--image-size`
    /// says otherwise.
    /// The Render window's settings with this command line's changes;
    /// fails if an environment file can not be read.
    pub fn render_options(&self, base: &RenderOptions) -> Result<RenderOptions> {
        let r = &self.render;
        let mut options = base.clone();
        if let Some(samples) = r.samples {
            options.samples = samples;
        }
        if let Some(bounces) = r.bounces {
            options.bounces = bounces;
        }
        options.denoise &= r.denoise;
        if let Some(aperture) = r.aperture {
            options.depth_of_field = true;
            options.aperture = aperture;
        }
        if r.focus.is_some() {
            options.focus = r.focus;
        }
        if let Some(name) = &r.environment {
            options.lighting.environment = match Environment::from_key(name) {
                Some(environment) => environment,
                None => {
                    let image = EnvImage::open(Path::new(name))
                        .with_context(|| format!("--environment `{name}`"))?;
                    Environment::Image(std::sync::Arc::new(image))
                }
            };
        }
        Ok(options)
    }

    pub fn image_request(&self, size: (u32, u32)) -> Option<(PathBuf, ExportOptions)> {
        let path = self.image.clone()?;
        let (width, height) = self.image_size.unwrap_or(size);
        let format = self.image_format.or_else(|| ImageFormat::from_path(&path))?;
        let options = ExportOptions {
            width,
            height,
            format,
            transparent: self.transparent,
            dpi: self.dpi,
            marks: false,
        };
        Some((path, options))
    }

    /// The Cartesian direction `--along` or `--normal` asks to look along
    /// (toward the viewer); none for molecules.
    pub fn view_direction(&self, lattice: Option<&mergen3d_core::Lattice>) -> Option<glam::Vec3> {
        let lattice = lattice?;
        let direction = match self.view? {
            ViewDirection::Along(uvw) => {
                lattice.to_cartesian(glam::DVec3::from(uvw.map(f64::from)))
            }
            ViewDirection::Normal(hkl) => {
                lattice.reciprocal().to_cartesian(glam::DVec3::from(hkl.map(f64::from)))
            }
        };
        Some(direction.as_vec3())
    }

    /// Whether `option`, one of [`OVER_SETTINGS`], was given.
    pub fn gave(&self, option: &str) -> bool {
        self.given.contains(&option)
    }
}

/// Options that win over what the settings file says, if they are given.
const OVER_SETTINGS: [&str; 5] = ["--size", "--lighting", "--pastel", "--style", "--colors"];

/// Panels `--tab` brings to the front.
pub const TABS: [&str; 10] = [
    "output",
    "atoms",
    "summary",
    "symmetry",
    "map",
    "diffraction",
    "analysis",
    "modes",
    "calculation",
    "log",
];

/// Names `--show` accepts.
pub const WINDOWS: [&str; 25] = [
    "properties",
    "atoms",
    "bond-style",
    "boundary",
    "bonds",
    "polyhedra",
    "planes",
    "vectors",
    "isosurfaces",
    "slices",
    "arithmetic",
    "integrals",
    "volume",
    "measurements",
    "orientation",
    "phase",
    "export",
    "render",
    "elements",
    "data",
    "new",
    "transform",
    "preferences",
    "shortcuts",
    "palette",
];

impl Default for Args {
    fn default() -> Self {
        Self {
            open: None,
            more: Vec::new(),
            supercell: [12; 3],
            demo: false,
            window_size: (1600, 900),
            settings: None,
            no_settings: false,
            given: Vec::new(),
            vsync: true,
            benchmark_frames: None,
            screenshot: None,
            offscreen: None,
            lighting: Lighting::Realistic,
            stylize: Stylize::Toon,
            pastel: PASTEL,
            style: AtomStyle::BallAndStick,
            zoom: 1.0,
            background: None,
            select: None,
            tab: None,
            filter: None,
            phases: Vec::new(),
            save_project: None,
            labels: LabelMode::Off,
            boundary: None,
            colors: ColorScheme::Jmol,
            show: Vec::new(),
            window_shot: None,
            planes: Vec::new(),
            hydrogen_bonds: false,
            ellipsoids: None,
            vectors: None,
            measure: Vec::new(),
            view: None,
            image: None,
            image_size: None,
            image_format: None,
            transparent: false,
            dpi: 300.0,
            render: RenderArgs::default(),
            isosurfaces: IsoArgs::default(),
            slices: SliceArgs::default(),
            arithmetic: ArithArgs::default(),
            integrals: IntegrateArgs::default(),
            volume: VolumeArgs::default(),
            diffraction: DiffractionArgs::default(),
            analysis: AnalysisArgs::default(),
            new: None,
            edit: false,
            edits: Vec::new(),
            keep_symmetry: true,
            save_structure: None,
            spread: false,
            seed: 1,
            playback: PlaybackArgs::default(),
            lammps_types: Vec::new(),
            video: VideoArgs::default(),
            mode: ModeArgs::default(),
        }
    }
}

/// A move or turn of the selected atoms asked for at start.
#[derive(Clone, Debug, PartialEq)]
pub enum EditArg {
    /// By a Cartesian shift (Å).
    Move([f64; 3]),
    /// By degrees about axis 0, 1 or 2: x, y, z, or a, b, c if `lattice`.
    Turn {
        degrees: f64,
        axis: usize,
        lattice: bool,
    },
    /// Make them this element.
    Element(Element),
    Delete,
    /// Add an atom at fractional coordinates of a crystal (Å for a
    /// molecule).
    Add(Element, [f64; 3]),
    /// Give the crystal this cell: a, b, c (Å), α, β, γ (°), its atoms
    /// keeping their fractional coordinates.
    Cell([f64; 6]),
    /// Give the crystal this space group (a number or a symbol), its atoms
    /// made again from its sites.
    SpaceGroup(String),
    /// Fix them along these axes and free them along the others
    /// (selective dynamics).
    Fix([bool; 3]),
    /// Make a supercell of the opened structure (the demo is built at
    /// this size instead).
    Supercell([u32; 3]),
    /// Change the cell: rows give the new vectors in terms of a, b, c;
    /// `origin` is the new one in fractions of a, b, c.
    Transform {
        matrix: [[f64; 3]; 3],
        origin: [f64; 3],
    },
    /// Make the Niggli-reduced or a standard cell.
    Reduce(ReduceArg),
    /// Lengthen a, b, c by these percentages.
    Strain([f64; 3]),
    /// Strain by a Cartesian tensor in percent, Voigt order.
    StrainTensor([f64; 6]),
    /// Substitute atoms (with `to`) or remove them (without), chosen among
    /// `from`: an element, a site label, or `selection`.
    Dope {
        from: String,
        to: Option<Element>,
        amount: Amount,
    },
    /// Group the atoms by element.
    SortAtoms,
    /// Cut the crystal into a slab along `hkl`; without a termination, the
    /// first with matching faces.
    Slab {
        hkl: [i32; 3],
        spec: SlabSpec,
        termination: Option<usize>,
    },
    /// Stack the crystal of file `film` on the crystal, in match `choice`
    /// (from 1) of those found.
    Interface {
        film: PathBuf,
        choice: usize,
        options: MatchOptions,
        spec: InterfaceSpec,
    },
    /// Put `molecule` (a ready one or a file) on the `number`-th class
    /// (from 1) of `site` sites, or of all sites without one.
    Adsorb {
        molecule: String,
        site: Option<String>,
        number: usize,
        height: Option<f64>,
        turn: f64,
    },
    /// Select the atoms lower than this height (Å).
    SelectBelow(f64),
}

/// A cell `--reduce` makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReduceArg {
    Niggli,
    Primitive,
    Conventional,
}

#[derive(Debug, PartialEq)]
#[expect(clippy::large_enum_variant, reason = "parsed once at start")]
pub enum Command {
    Run(Args),
    Help,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command> {
    let mut parsed = Args::default();
    let mut supercell_given = false;
    // Options that only mean something with --video, and --frames.
    let mut video_flag = false;
    let mut frames_given = false;
    // Options that only mean something with --mode.
    let mut mode_flag = false;
    let mut fps_given = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().with_context(|| format!("{name} needs a value"));
        parsed.given.extend(OVER_SETTINGS.into_iter().find(|name| *name == arg));
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--demo" => parsed.demo = true,
            "--supercell" => {
                parsed.supercell = parse_cells(&value("--supercell")?)?;
                parsed.edits.push(EditArg::Supercell(parsed.supercell));
                supercell_given = true;
            }
            "--size" => parsed.window_size = parse_size(&value("--size")?)?,
            "--settings" => parsed.settings = Some(PathBuf::from(value("--settings")?)),
            "--no-settings" => parsed.no_settings = true,
            "--no-vsync" => parsed.vsync = false,
            "--benchmark" => {
                let frames: u32 = parse_number(&value("--benchmark")?, "--benchmark")?;
                if frames == 0 {
                    bail!("--benchmark needs at least one frame");
                }
                parsed.benchmark_frames = Some(frames);
            }
            "--screenshot" => parsed.screenshot = Some(PathBuf::from(value("--screenshot")?)),
            "--offscreen" => parsed.offscreen = Some(parse_size(&value("--offscreen")?)?),
            "--lighting" => {
                let mode = value("--lighting")?.to_lowercase();
                (parsed.lighting, parsed.stylize) = match mode.as_str() {
                    "realistic" => (Lighting::Realistic, Stylize::Toon),
                    "classic" => (Lighting::Classic, Stylize::Toon),
                    "stylized" | "toon" => (Lighting::Stylized, Stylize::Toon),
                    "pastel" => (Lighting::Stylized, Stylize::Pastel),
                    other => {
                        bail!("--lighting: `{other}` is not realistic, classic, stylized or pastel")
                    }
                }
            }
            "--pastel" => {
                let amount: f32 = parse_number(&value("--pastel")?, "--pastel")?;
                if !(0.0..=1.0).contains(&amount) {
                    bail!("--pastel must be between 0 and 1");
                }
                parsed.pastel = amount;
            }
            "--style" => {
                parsed.style = parse_style(&value("--style")?).context("--style")?;
            }
            "--background" => parsed.background = Some(parse_hex_color(&value("--background")?)?),
            "--select" => parsed.select = Some(value("--select")?),
            "--edit" => parsed.edit = true,
            "--no-symmetry" => parsed.keep_symmetry = false,
            "--move" => {
                let text = value("--move")?;
                let numbers: Vec<f64> = text
                    .split(',')
                    .map(|n| parse_number(n.trim(), "--move"))
                    .collect::<Result<_>>()?;
                let [x, y, z] = numbers[..] else {
                    bail!("--move needs a shift DX,DY,DZ in Å, e.g. 0,0,0.5");
                };
                if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                    bail!("--move: the shift must be finite");
                }
                parsed.edits.push(EditArg::Move([x, y, z]));
            }
            "--turn" => parsed.edits.push(parse_turn(&value("--turn")?)?),
            "--delete" => parsed.edits.push(EditArg::Delete),
            "--element" => {
                let text = value("--element")?;
                let element = Element::from_symbol(&text)
                    .filter(|e| !e.is_dummy())
                    .with_context(|| format!("--element: `{text}` is not an element"))?;
                parsed.edits.push(EditArg::Element(element));
            }
            "--add" => parsed.edits.push(parse_add(&value("--add")?)?),
            "--new" => {
                parsed.new = Some(match value("--new")?.as_str() {
                    "crystal" => true,
                    "molecule" => false,
                    other => bail!("--new: `{other}` is not crystal or molecule"),
                });
            }
            "--cell" => {
                let text = value("--cell")?;
                let numbers: Vec<f64> = text
                    .split(',')
                    .map(|n| parse_number(n.trim(), "--cell"))
                    .collect::<Result<_>>()?;
                let Ok(cell) = <[f64; 6]>::try_from(numbers) else {
                    bail!("--cell needs A,B,C,ALPHA,BETA,GAMMA, e.g. 5.64,5.64,5.64,90,90,90");
                };
                parsed.edits.push(EditArg::Cell(cell));
            }
            "--space-group" => parsed.edits.push(EditArg::SpaceGroup(value("--space-group")?)),
            "--fix" => {
                let text = value("--fix")?;
                let mut axes = [false; 3];
                if text != "none" {
                    for c in text.chars() {
                        let Some(axis) = "xyz".find(c.to_ascii_lowercase()) else {
                            bail!("--fix needs axes such as xyz or z, or none (`{text}`)");
                        };
                        axes[axis] = true;
                    }
                }
                parsed.edits.push(EditArg::Fix(axes));
            }
            "--transform" => {
                let matrix = parse_matrix(&value("--transform")?)?;
                parsed.edits.push(EditArg::Transform { matrix, origin: [0.0; 3] });
            }
            "--origin" => {
                let text = value("--origin")?;
                let Some(EditArg::Transform { origin, .. }) = parsed.edits.last_mut() else {
                    bail!("--origin must follow a --transform");
                };
                *origin = parse_fractions::<3>(&text, "--origin")?;
            }
            "--reduce" => {
                let cell = match value("--reduce")?.to_lowercase().as_str() {
                    "niggli" => ReduceArg::Niggli,
                    "primitive" => ReduceArg::Primitive,
                    "conventional" => ReduceArg::Conventional,
                    other => bail!("--reduce: `{other}` is not niggli, primitive or conventional"),
                };
                parsed.edits.push(EditArg::Reduce(cell));
            }
            "--strain" => {
                let percent = parse_fractions::<3>(&value("--strain")?, "--strain")?;
                parsed.edits.push(EditArg::Strain(percent));
            }
            "--strain-tensor" => {
                let voigt = parse_fractions::<6>(&value("--strain-tensor")?, "--strain-tensor")?;
                parsed.edits.push(EditArg::StrainTensor(voigt));
            }
            "--substitute" => parsed.edits.push(parse_dope(&value("--substitute")?, true)?),
            "--vacancy" => parsed.edits.push(parse_dope(&value("--vacancy")?, false)?),
            "--spread" => parsed.spread = true,
            "--sort-atoms" => parsed.edits.push(EditArg::SortAtoms),
            "--slab" => {
                let text = value("--slab")?;
                let hkl = surface::parse_miller(&text)
                    .map_err(|e| anyhow::anyhow!("--slab: {e} (`{text}`)"))?;
                parsed.edits.push(EditArg::Slab {
                    hkl,
                    spec: SlabSpec::default(),
                    termination: None,
                });
            }
            "--layers" | "--thickness" | "--termination" | "--same-faces" | "--at-bottom"
            | "--fix-bottom" => {
                let name = arg.as_str();
                let text = match name {
                    "--same-faces" | "--at-bottom" => String::new(),
                    _ => value(name)?,
                };
                let Some(EditArg::Slab { spec, termination, .. }) = parsed.edits.last_mut() else {
                    bail!("{name} must follow a --slab");
                };
                match name {
                    "--layers" => {
                        let n: u32 = parse_number(&text, name)?;
                        if n == 0 {
                            bail!("--layers: at least 1");
                        }
                        spec.thickness = Thickness::Layers(n);
                    }
                    "--thickness" => {
                        let t: f64 = parse_number(&text, name)?;
                        if !t.is_finite() || t <= 0.0 {
                            bail!("--thickness must be positive");
                        }
                        spec.thickness = Thickness::Angstrom(t);
                    }
                    "--termination" => {
                        let n: usize = parse_number(&text, name)?;
                        if n == 0 {
                            bail!("--termination counts from 1");
                        }
                        *termination = Some(n - 1);
                    }
                    "--same-faces" => spec.same_faces = true,
                    "--at-bottom" => spec.at_bottom = true,
                    _ => spec.fix_bottom = parse_number(&text, name)?,
                }
            }
            "--vacuum" => {
                let vacuum: f64 = parse_number(&value("--vacuum")?, "--vacuum")?;
                if !vacuum.is_finite() || vacuum < 0.0 {
                    bail!("--vacuum must not be negative");
                }
                match parsed.edits.last_mut() {
                    Some(EditArg::Slab { spec, .. }) => spec.vacuum = vacuum,
                    Some(EditArg::Interface { spec, .. }) => spec.vacuum = vacuum,
                    _ => bail!("--vacuum must follow a --slab or an --interface"),
                }
            }
            "--interface" => parsed.edits.push(EditArg::Interface {
                film: PathBuf::from(value("--interface")?),
                choice: 1,
                options: MatchOptions::default(),
                spec: InterfaceSpec::default(),
            }),
            "--interface-match" | "--interface-gap" | "--interface-strain" | "--max-area"
            | "--match-tolerance" => {
                let name = arg.as_str();
                let text = value(name)?;
                let Some(EditArg::Interface { choice, options, spec, .. }) =
                    parsed.edits.last_mut()
                else {
                    bail!("{name} must follow an --interface");
                };
                match name {
                    "--interface-match" => {
                        *choice = parse_number(&text, name)?;
                        if *choice == 0 {
                            bail!("--interface-match counts from 1");
                        }
                    }
                    "--interface-gap" => spec.gap = parse_number(&text, name)?,
                    "--interface-strain" => {
                        spec.strain = match text.to_lowercase().as_str() {
                            "film" => StrainOn::Film,
                            "substrate" => StrainOn::Substrate,
                            "both" => StrainOn::Both,
                            other => bail!("{name}: `{other}` is not film, substrate or both"),
                        }
                    }
                    "--max-area" => options.max_area = parse_number(&text, name)?,
                    _ => options.length_tolerance = parse_number::<f64>(&text, name)? / 100.0,
                }
            }
            "--adsorb" => parsed.edits.push(parse_adsorb(&value("--adsorb")?)?),
            "--adsorb-height" | "--adsorb-turn" => {
                let name = arg.as_str();
                let number: f64 = parse_number(&value(name)?, name)?;
                let Some(EditArg::Adsorb { height, turn, .. }) = parsed.edits.last_mut() else {
                    bail!("{name} must follow an --adsorb");
                };
                if name == "--adsorb-height" {
                    if !number.is_finite() || number <= 0.0 {
                        bail!("--adsorb-height must be positive");
                    }
                    *height = Some(number);
                } else {
                    *turn = number;
                }
            }
            "--select-below" => {
                let height = parse_number(&value("--select-below")?, "--select-below")?;
                parsed.edits.push(EditArg::SelectBelow(height));
            }
            "--seed" => parsed.seed = parse_number(&value("--seed")?, "--seed")?,
            "--save-structure" => {
                parsed.save_structure = Some(PathBuf::from(value("--save-structure")?));
            }
            "--tab" => {
                let tab = value("--tab")?.to_lowercase();
                if !TABS.contains(&tab.as_str()) {
                    bail!("--tab: `{tab}` is not one of {}", TABS.join(", "));
                }
                parsed.tab = Some(tab);
            }
            "--filter" => parsed.filter = Some(value("--filter")?),
            "--phase" => parsed.phases.push(parse_phase(&value("--phase")?)?),
            "--save-project" => {
                parsed.save_project = Some(PathBuf::from(value("--save-project")?));
            }
            "--labels" => {
                parsed.labels = match value("--labels")?.to_lowercase().as_str() {
                    "off" => LabelMode::Off,
                    "selected" => LabelMode::Selected,
                    "all" => LabelMode::All,
                    other => bail!("--labels: `{other}` is not off, selected or all"),
                }
            }
            "--boundary" => parsed.boundary = Some(parse_range(&value("--boundary")?)?),
            "--colors" => {
                parsed.colors = match value("--colors")?.to_lowercase().as_str() {
                    "jmol" => ColorScheme::Jmol,
                    "rasmol" => ColorScheme::Rasmol,
                    other => bail!("--colors: `{other}` is not jmol or rasmol"),
                }
            }
            "--show" => {
                let window = value("--show")?.to_lowercase();
                if !WINDOWS.contains(&window.as_str()) {
                    bail!("--show: `{window}` is not one of {}", WINDOWS.join(", "));
                }
                parsed.show.push(window);
            }
            "--window-shot" => parsed.window_shot = Some(PathBuf::from(value("--window-shot")?)),
            "--image" => parsed.image = Some(PathBuf::from(value("--image")?)),
            "--image-size" => {
                let (w, h) = parse_size(&value("--image-size")?)?;
                if w > MAX_SIDE || h > MAX_SIDE {
                    bail!("--image-size: at most {MAX_SIDE} pixels a side");
                }
                parsed.image_size = Some((w, h));
            }
            "--image-format" => {
                let text = value("--image-format")?;
                parsed.image_format = Some(ImageFormat::parse(&text).with_context(|| {
                    format!("--image-format: `{text}` is not png8, png16, tiff16, exr, svg or pdf")
                })?);
            }
            "--transparent" => parsed.transparent = true,
            "--dpi" => {
                let dpi: f32 = parse_number(&value("--dpi")?, "--dpi")?;
                if !(1.0..=100_000.0).contains(&dpi) {
                    bail!("--dpi must be between 1 and 100000");
                }
                parsed.dpi = dpi;
            }
            "--render" => parsed.render.on = true,
            "--samples" => {
                let samples: u32 = parse_number(&value("--samples")?, "--samples")?;
                if !(1..=RenderOptions::MAX_SAMPLES).contains(&samples) {
                    bail!("--samples must be between 1 and {}", RenderOptions::MAX_SAMPLES);
                }
                parsed.render.samples = Some(samples);
            }
            "--bounces" => {
                let bounces: u32 = parse_number(&value("--bounces")?, "--bounces")?;
                if !(1..=32).contains(&bounces) {
                    bail!("--bounces must be between 1 and 32");
                }
                parsed.render.bounces = Some(bounces);
            }
            "--environment" => parsed.render.environment = Some(value("--environment")?),
            "--no-denoise" => parsed.render.denoise = false,
            "--aperture" => {
                let aperture: f32 = parse_number(&value("--aperture")?, "--aperture")?;
                if !(aperture > 0.0 && aperture <= 100.0) {
                    bail!("--aperture is a lens radius in Å, above 0 and at most 100");
                }
                parsed.render.aperture = Some(aperture);
            }
            "--focus" => {
                let focus: f32 = parse_number(&value("--focus")?, "--focus")?;
                if !(focus > 0.0 && focus.is_finite()) {
                    bail!("--focus is a distance in Å, above 0");
                }
                parsed.render.focus = Some(focus);
            }
            "--plane" => parsed.planes.push(parse_plane(&value("--plane")?)?),
            "--hbonds" => parsed.hydrogen_bonds = true,
            "--ellipsoids" => {
                let percent: f32 = parse_number(&value("--ellipsoids")?, "--ellipsoids")?;
                if !(1.0..=99.0).contains(&percent) {
                    bail!("--ellipsoids: the probability must be 1 to 99 %");
                }
                parsed.ellipsoids = Some(percent / 100.0);
            }
            "--vectors" => parsed.vectors = Some(parse_vectors(&value("--vectors")?)?),
            "--isosurface" => {
                let text = value("--isosurface")?;
                let levels: Vec<f32> = text
                    .split(',')
                    .map(|n| parse_number(n.trim(), "--isosurface"))
                    .collect::<Result<_>>()?;
                if levels.iter().any(|l| !l.is_finite()) {
                    bail!("--isosurface: levels must be finite numbers");
                }
                parsed.isosurfaces.levels = levels;
            }
            "--iso-field" => parsed.isosurfaces.field = Some(value("--iso-field")?),
            "--iso-opacity" => {
                let opacity: f32 = parse_number(&value("--iso-opacity")?, "--iso-opacity")?;
                if !(0.0..=1.0).contains(&opacity) {
                    bail!("--iso-opacity: the opacity must be 0 to 1");
                }
                parsed.isosurfaces.opacity = Some(opacity);
            }
            "--no-isosurfaces" => parsed.isosurfaces.hide = true,
            "--color-by" => parsed.isosurfaces.color_by = Some(value("--color-by")?),
            "--color-scale" => {
                let name = value("--color-scale")?;
                parsed.isosurfaces.gradient = Some(Gradient::named(&name).with_context(|| {
                    format!(
                        "--color-scale: `{name}` is not diverging, spectrum, heat, gray or viridis"
                    )
                })?);
            }
            "--color-range" => {
                parsed.isosurfaces.color_range =
                    Some(parse_value_range(&value("--color-range")?, "--color-range")?);
            }
            "--slice" => {
                let text = value("--slice")?;
                let (indices, at) = match text.split_once(':') {
                    Some((indices, at)) => (indices, Some(parse_number(at.trim(), "--slice")?)),
                    None => (text.as_str(), None),
                };
                if at.is_some_and(|a: f64| !a.is_finite()) {
                    bail!("--slice: the plane's place must be a finite number");
                }
                parsed.slices.planes.push((parse_indices(indices, "--slice")?, at));
            }
            "--slice-atoms" => {
                let text = value("--slice-atoms")?;
                let numbers: Vec<usize> = text
                    .split(',')
                    .map(|n| parse_number(n.trim(), "--slice-atoms"))
                    .collect::<Result<_>>()?;
                let Ok(atoms) = <[usize; 3]>::try_from(numbers) else {
                    bail!("--slice-atoms needs three atom numbers, e.g. 1,2,5");
                };
                if atoms.contains(&0) {
                    bail!("--slice-atoms: atoms are numbered from 1");
                }
                parsed.slices.atoms.push(atoms);
            }
            "--slice-field" => parsed.slices.field = Some(value("--slice-field")?),
            "--slice-scale" => {
                let name = value("--slice-scale")?;
                parsed.slices.gradient = Some(Gradient::named(&name).with_context(|| {
                    format!(
                        "--slice-scale: `{name}` is not diverging, spectrum, heat, gray or viridis"
                    )
                })?);
            }
            "--slice-range" => {
                parsed.slices.range =
                    Some(parse_value_range(&value("--slice-range")?, "--slice-range")?);
            }
            "--volume" => parsed.volume.show = true,
            "--volume-field" => {
                parsed.volume.field = Some(value("--volume-field")?);
                parsed.volume.show = true;
            }
            "--volume-range" => {
                parsed.volume.range =
                    Some(parse_value_range(&value("--volume-range")?, "--volume-range")?);
                parsed.volume.show = true;
            }
            "--volume-log" | "--volume-linear" => {
                parsed.volume.logarithmic = Some(arg == "--volume-log");
                parsed.volume.show = true;
            }
            "--volume-colors" => {
                let name = value("--volume-colors")?;
                parsed.volume.gradient = Some(Gradient::named(&name).with_context(|| {
                    format!("--volume-colors: `{name}` is not diverging, spectrum, heat, gray or viridis")
                })?);
                parsed.volume.show = true;
            }
            "--volume-opacity" => {
                let name = value("--volume-opacity")?;
                parsed.volume.shape =
                    Some(crate::volume_render::OpacityShape::named(&name).with_context(|| {
                        format!("--volume-opacity: `{name}` is not ramp, valley, band or flat")
                    })?);
                parsed.volume.show = true;
            }
            "--volume-density" => {
                let density: f32 = parse_number(&value("--volume-density")?, "--volume-density")?;
                if !(0.0..=1.0).contains(&density) {
                    bail!("--volume-density: the density must be 0 to 1");
                }
                parsed.volume.density = Some(density);
                parsed.volume.show = true;
            }
            "--slice-log" => parsed.slices.logarithmic = Some(true),
            "--slice-linear" => parsed.slices.logarithmic = Some(false),
            "--contours" => {
                let n: u32 = parse_number(&value("--contours")?, "--contours")?;
                if n > 64 {
                    bail!("--contours: at most 64 lines");
                }
                parsed.slices.contours = Some(n);
            }
            "--slice-opacity" => {
                let opacity: f32 = parse_number(&value("--slice-opacity")?, "--slice-opacity")?;
                if !(0.0..=1.0).contains(&opacity) {
                    bail!("--slice-opacity: the opacity must be 0 to 1");
                }
                parsed.slices.opacity = Some(opacity);
            }
            "--map-image" => parsed.slices.map_image = Some(PathBuf::from(value("--map-image")?)),
            "--formula" => {
                let text = value("--formula")?;
                let (name, formula) = text
                    .split_once('=')
                    .with_context(|| format!("--formula: `{text}` is not NAME=EXPR"))?;
                let (name, formula) = (name.trim(), formula.trim());
                if name.is_empty() {
                    bail!("--formula: the field needs a name, as in diff=A-B");
                }
                mergen3d_core::Formula::parse(formula)
                    .with_context(|| format!("--formula: `{formula}` cannot be read"))?;
                parsed.arithmetic.formulas.push((name.to_owned(), formula.to_owned()));
            }
            "--operand" => {
                let text = value("--operand")?;
                parsed.arithmetic.operands.push(parse_operand(&text)?);
            }
            "--integrate" => {
                let text = value("--integrate")?;
                parsed.integrals.over = Some(parse_integrate(&text)?);
            }
            "--radii" => {
                let text = value("--radii")?;
                for part in text.split(',') {
                    let (symbol, radius) = part
                        .split_once('=')
                        .with_context(|| format!("--radii: `{part}` is not EL=R, as in Fe=1.3"))?;
                    let element = mergen3d_core::Element::from_symbol(symbol.trim())
                        .with_context(|| format!("--radii: `{symbol}` is not an element"))?;
                    let radius: f64 = parse_number(radius.trim(), "--radii")?;
                    if !(radius > 0.0 && radius <= 10.0) {
                        bail!("--radii: the radius must be more than 0 and at most 10 Å");
                    }
                    parsed.integrals.radii.push((element, radius));
                }
            }
            "--diffraction" => {
                parsed.diffraction.inputs.source = parse_beam(&value("--diffraction")?)?;
            }
            "--no-alpha2" => parsed.diffraction.inputs.doublet = false,
            "--two-theta" => {
                let text = value("--two-theta")?;
                let (lo, hi) = parse_value_range(&text, "--two-theta")?;
                if !(0.0..180.0).contains(&lo) || hi > 180.0 {
                    bail!("--two-theta: `{text}` must lie within 0:180 degrees");
                }
                parsed.diffraction.inputs.two_theta = [f64::from(lo), f64::from(hi)];
            }
            "--no-thermal" => {
                parsed.diffraction.inputs.thermal = false;
                parsed.diffraction.inputs.saed.thermal = false;
            }
            "--fwhm" => {
                let fwhm: f64 = parse_number(&value("--fwhm")?, "--fwhm")?;
                if !(0.001..=5.0).contains(&fwhm) {
                    bail!("--fwhm: the width must be 0.001 to 5 degrees");
                }
                parsed.diffraction.shape.width = Width::Constant(fwhm);
            }
            "--caglioti" => {
                let [u, v, w] = parse_fractions::<3>(&value("--caglioti")?, "--caglioti")?;
                parsed.diffraction.shape.width = Width::Caglioti { u, v, w };
            }
            "--eta" => {
                let eta: f64 = parse_number(&value("--eta")?, "--eta")?;
                if !(0.0..=1.0).contains(&eta) {
                    bail!("--eta: the Lorentzian fraction must be 0 to 1");
                }
                parsed.diffraction.shape.eta = eta;
            }
            "--step" => {
                let step: f64 = parse_number(&value("--step")?, "--step")?;
                if !(0.0005..=1.0).contains(&step) {
                    bail!("--step: the step must be 0.0005 to 1 degree");
                }
                parsed.diffraction.step = step;
            }
            "--measured" => parsed.diffraction.measured = Some(PathBuf::from(value("--measured")?)),
            "--peaks" => parsed.diffraction.peaks = Some(PathBuf::from(value("--peaks")?)),
            "--pattern" => parsed.diffraction.pattern = Some(PathBuf::from(value("--pattern")?)),
            "--powder-plot" => {
                parsed.diffraction.powder_plot =
                    Some(parse_plot_path(&value("--powder-plot")?, "--powder-plot")?);
            }
            "--spots" => parsed.diffraction.spots = Some(PathBuf::from(value("--spots")?)),
            "--saed-plot" => {
                parsed.diffraction.saed_plot =
                    Some(parse_plot_path(&value("--saed-plot")?, "--saed-plot")?);
            }
            "--zone" => {
                parsed.diffraction.inputs.saed.zone = parse_indices(&value("--zone")?, "--zone")?;
            }
            "--voltage" => {
                let kv: f64 = parse_number(&value("--voltage")?, "--voltage")?;
                if !(1.0..=3000.0).contains(&kv) {
                    bail!("--voltage: the voltage must be 1 to 3000 kV");
                }
                parsed.diffraction.inputs.saed.voltage = kv;
            }
            "--camera-length" => {
                let mm: f64 = parse_number(&value("--camera-length")?, "--camera-length")?;
                if !(1.0..=10000.0).contains(&mm) {
                    bail!("--camera-length: the length must be 1 to 10000 mm");
                }
                parsed.diffraction.inputs.saed.camera_length = mm;
            }
            "--g-max" => {
                let g: f64 = parse_number(&value("--g-max")?, "--g-max")?;
                if !(0.2..=5.0).contains(&g) {
                    bail!("--g-max: the reach must be 0.2 to 5 Å⁻¹");
                }
                parsed.diffraction.inputs.saed.g_max = g;
            }
            "--sites" => parsed.analysis.sites = Some(PathBuf::from(value("--sites")?)),
            "--gga" => parsed.analysis.gga = true,
            "--rdf" => parsed.analysis.rdf = Some(PathBuf::from(value("--rdf")?)),
            "--rdf-plot" => {
                parsed.analysis.rdf_plot =
                    Some(parse_plot_path(&value("--rdf-plot")?, "--rdf-plot")?);
            }
            "--rdf-max" => {
                let r: f64 = parse_number(&value("--rdf-max")?, "--rdf-max")?;
                if !(1.0..=50.0).contains(&r) {
                    bail!("--rdf-max: the range must be 1 to 50 Å");
                }
                parsed.analysis.rdf_settings.r_max = r;
            }
            "--rdf-step" => {
                let step: f64 = parse_number(&value("--rdf-step")?, "--rdf-step")?;
                if !(0.001..=0.5).contains(&step) {
                    bail!("--rdf-step: the step must be 0.001 to 0.5 Å");
                }
                parsed.analysis.rdf_settings.step = step;
            }
            "--rdf-sigma" => {
                let sigma: f64 = parse_number(&value("--rdf-sigma")?, "--rdf-sigma")?;
                if !(0.0..=1.0).contains(&sigma) {
                    bail!("--rdf-sigma: the smoothing must be 0 to 1 Å");
                }
                parsed.analysis.rdf_settings.sigma = sigma;
            }
            "--rdf-pairs" => parsed.analysis.rdf_pairs = parse_pairs(&value("--rdf-pairs")?)?,
            "--rdf-n" => parsed.analysis.rdf_running = true,
            "--wulff" => {
                let (families, unit) = parse_families(&value("--wulff")?)?;
                parsed.analysis.wulff = families;
                if parsed.analysis.wulff_unit.is_none() {
                    parsed.analysis.wulff_unit = unit;
                }
            }
            "--wulff-unit" => {
                let text = value("--wulff-unit")?;
                parsed.analysis.wulff_unit = Some(match text.to_ascii_lowercase().as_str() {
                    "j" | "j/m2" | "j/m²" => EnergyUnit::JoulesPerSquareMetre,
                    "ev" | "ev/a2" | "ev/å²" => EnergyUnit::ElectronVoltsPerSquareAngstrom,
                    _ => bail!("--wulff-unit: `{text}` is not j or ev"),
                });
            }
            "--wulff-plot" => {
                parsed.analysis.wulff_plot =
                    Some(parse_plot_path(&value("--wulff-plot")?, "--wulff-plot")?);
            }
            "--wulff-table" => {
                parsed.analysis.wulff_table = Some(PathBuf::from(value("--wulff-table")?));
            }
            "--md" => parsed.analysis.md = Some(PathBuf::from(value("--md")?)),
            "--md-plot" => {
                parsed.analysis.md_plot = Some(parse_plot_path(&value("--md-plot")?, "--md-plot")?);
            }
            "--md-range" => {
                let text = value("--md-range")?;
                let (from, to) =
                    text.split_once(':').context("--md-range: give two times, as in 1:7")?;
                let from: f64 = parse_number(from, "--md-range")?;
                let to: f64 = parse_number(to, "--md-range")?;
                if !(from >= 0.0 && to > from && to.is_finite()) {
                    bail!("--md-range: the second time must come after the first");
                }
                parsed.analysis.md_range = Some([from, to]);
            }
            "--msd" => parsed.analysis.msd = Some(PathBuf::from(value("--msd")?)),
            "--msd-plot" => {
                parsed.analysis.msd_plot =
                    Some(parse_plot_path(&value("--msd-plot")?, "--msd-plot")?);
            }
            "--msd-directions" => {
                parsed.analysis.msd_directions = Some(match value("--msd-directions")?.as_str() {
                    "space" => Directions::Space,
                    "plane" => Directions::Plane,
                    "normal" => Directions::Normal,
                    other => bail!("--msd-directions: `{other}` is not space, plane or normal"),
                });
            }
            "--msd-start" => {
                parsed.analysis.msd_start = Some(match value("--msd-start")?.as_str() {
                    "every" => Start::Every,
                    "first" => Start::First,
                    other => bail!("--msd-start: `{other}` is not every or first"),
                });
            }
            "--md-rdf" => parsed.analysis.md_rdf = Some(PathBuf::from(value("--md-rdf")?)),
            "--md-rdf-plot" => {
                parsed.analysis.md_rdf_plot =
                    Some(parse_plot_path(&value("--md-rdf-plot")?, "--md-rdf-plot")?);
            }
            "--steps" => parsed.analysis.steps = Some(PathBuf::from(value("--steps")?)),
            "--steps-plot" => {
                parsed.analysis.steps_plot =
                    Some(parse_plot_path(&value("--steps-plot")?, "--steps-plot")?);
            }
            "--measure" => {
                let text = value("--measure")?;
                let spheres: Vec<u32> = text
                    .split(',')
                    .map(|n| parse_number(n.trim(), "--measure"))
                    .collect::<Result<_>>()?;
                if !(2..=4).contains(&spheres.len()) {
                    bail!("--measure takes 2, 3 or 4 sphere indices, e.g. 0,1");
                }
                parsed.measure.push(spheres);
            }
            "--along" => {
                let uvw = parse_indices(&value("--along")?, "--along")?;
                parsed.view = Some(ViewDirection::Along(uvw));
            }
            "--normal" => {
                parsed.view =
                    Some(ViewDirection::Normal(parse_indices(&value("--normal")?, "--normal")?));
            }
            "--frame" => {
                let frame: usize = parse_number(&value("--frame")?, "--frame")?;
                if frame == 0 {
                    bail!("--frame counts from 1");
                }
                parsed.playback.frame = Some(frame - 1);
            }
            "--play" => parsed.playback.play = true,
            "--fps" => {
                let fps: f32 = parse_number(&value("--fps")?, "--fps")?;
                if !FPS_RANGE.contains(&fps) {
                    bail!("--fps must be between {} and {}", FPS_RANGE.start(), FPS_RANGE.end());
                }
                parsed.playback.settings.fps = fps;
                fps_given = true;
            }
            "--repeat" => {
                let text = value("--repeat")?;
                parsed.playback.settings.repeat = Repeat::from_name(&text)
                    .with_context(|| format!("--repeat: `{text}` is not loop, once or bounce"))?;
            }
            "--between" => {
                let between: u32 = parse_number(&value("--between")?, "--between")?;
                if between > MAX_BETWEEN {
                    bail!("--between must be at most {MAX_BETWEEN}");
                }
                parsed.playback.settings.between = between;
            }
            "--dt" => {
                let dt: f64 = parse_number(&value("--dt")?, "--dt")?;
                if !(dt >= 0.0 && dt.is_finite()) {
                    bail!("--dt must be 0 or more femtoseconds");
                }
                parsed.playback.settings.dt_fs = dt;
            }
            "--unwrap" => parsed.playback.settings.unwrap = true,
            "--mode" => {
                let text = value("--mode")?;
                parsed.mode.key =
                    Some(crate::modes::parse_mode(&text).map_err(anyhow::Error::msg)?);
            }
            "--mode-amplitude" => {
                let amplitude: f64 = parse_number(&value("--mode-amplitude")?, "--mode-amplitude")?;
                let range = crate::modes::AMPLITUDE_RANGE;
                if !range.contains(&amplitude) {
                    bail!("--mode-amplitude must be {} to {} Å", range.start(), range.end());
                }
                parsed.mode.settings.amplitude = amplitude;
                mode_flag = true;
            }
            "--mode-phase" => {
                let phase: f64 = parse_number(&value("--mode-phase")?, "--mode-phase")?;
                if !phase.is_finite() {
                    bail!("--mode-phase must be a number of degrees");
                }
                parsed.mode.settings.phase = phase;
                mode_flag = true;
            }
            "--mode-frames" => {
                let frames: u32 = parse_number(&value("--mode-frames")?, "--mode-frames")?;
                let range = crate::modes::FRAMES_RANGE;
                if !range.contains(&frames) {
                    bail!("--mode-frames must be {} to {}", range.start(), range.end());
                }
                parsed.mode.settings.frames = frames;
                mode_flag = true;
            }
            "--mode-supercell" => {
                let text = value("--mode-supercell")?;
                parsed.mode.settings.multiples = crate::modes::parse_multiples(&text)
                    .map_err(|e| anyhow::anyhow!("--mode-supercell: {e}"))?;
                mode_flag = true;
            }
            "--keep-bonds" => parsed.playback.settings.keep_bonds = true,
            "--trail" => {
                let length: u32 = parse_number(&value("--trail")?, "--trail")?;
                if !(1..=MAX_TRAIL_LENGTH).contains(&length) {
                    bail!("--trail must be 1 to {MAX_TRAIL_LENGTH} frames");
                }
                parsed.playback.settings.trails = true;
                parsed.playback.settings.trail_length = length;
            }
            "--lammps-types" => {
                parsed.lammps_types = parse_lammps_types(&value("--lammps-types")?)?;
            }
            "--video" => parsed.video.path = Some(PathBuf::from(value("--video")?)),
            "--video-codec" => {
                parsed.video.h264 = match value("--video-codec")?.to_ascii_lowercase().as_str() {
                    "av1" => false,
                    "h264" | "h.264" | "avc" => true,
                    other => bail!("--video-codec: `{other}` is not av1 or h264"),
                };
                video_flag = true;
            }
            "--video-size" => {
                let (w, h) = parse_size(&value("--video-size")?)?;
                if w > VIDEO_MAX_SIDE || h > VIDEO_MAX_SIDE {
                    bail!("--video-size: at most {VIDEO_MAX_SIDE} pixels a side");
                }
                parsed.video.size = Some((w, h));
                video_flag = true;
            }
            "--video-fps" => {
                let fps: u32 = parse_number(&value("--video-fps")?, "--video-fps")?;
                if !VIDEO_FPS.contains(&fps) {
                    bail!("--video-fps must be {} to {}", VIDEO_FPS.start(), VIDEO_FPS.end());
                }
                parsed.video.fps = fps;
                video_flag = true;
            }
            "--video-quality" => {
                let quality: u8 = parse_number(&value("--video-quality")?, "--video-quality")?;
                if quality > 100 {
                    bail!("--video-quality must be 0 to 100");
                }
                parsed.video.quality = quality;
                video_flag = true;
            }
            "--video-length" => {
                let length: usize = parse_number(&value("--video-length")?, "--video-length")?;
                if !crate::animation::LENGTH_RANGE.contains(&length) {
                    bail!(
                        "--video-length must be {} to {} frames",
                        crate::animation::LENGTH_RANGE.start(),
                        crate::animation::LENGTH_RANGE.end()
                    );
                }
                parsed.video.length = length;
                video_flag = true;
            }
            "--frames" => {
                parsed.video.frames = parse_frames(&value("--frames")?)?;
                frames_given = true;
            }
            "--turntable" => {
                let degrees: f32 = parse_number(&value("--turntable")?, "--turntable")?;
                if !(degrees.is_finite() && degrees.abs() <= 3600.0) {
                    bail!("--turntable must be -3600 to 3600 degrees");
                }
                parsed.video.turntable = degrees;
                video_flag = true;
            }
            "--time-label" => {
                parsed.video.time_label = true;
                video_flag = true;
            }
            "--save-trajectory" => {
                parsed.video.save_trajectory = Some(PathBuf::from(value("--save-trajectory")?));
            }
            "--zoom" => {
                let zoom: f32 = parse_number(&value("--zoom")?, "--zoom")?;
                if !(0.01..=100.0).contains(&zoom) {
                    bail!("--zoom must be between 0.01 and 100");
                }
                parsed.zoom = zoom;
            }
            other if other.starts_with('-') => bail!("unknown option `{other}`\n\n{USAGE}"),
            file if parsed.open.is_none() => parsed.open = Some(PathBuf::from(file)),
            file => parsed.more.push(PathBuf::from(file)),
        }
    }
    if parsed.settings.is_some() && parsed.no_settings {
        bail!("--settings and --no-settings do not go together");
    }
    if parsed.settings.is_some() && parsed.offscreen.is_some() {
        bail!("--settings is for the window: --offscreen reads none");
    }
    if parsed.new.is_some() && parsed.open.is_some() {
        bail!("--new starts an empty structure: give no file with it");
    }
    if parsed.screenshot.is_some()
        && parsed.benchmark_frames.is_none()
        && parsed.offscreen.is_none()
    {
        bail!("--screenshot is only used together with --benchmark or --offscreen");
    }
    let structure_given = parsed.open.is_some() || parsed.new.is_some();
    if parsed.demo && structure_given {
        bail!("--demo is not used together with a file or --new");
    }
    // Without a file, --supercell sizes the demo, so it shows it.
    parsed.demo |= supercell_given && !structure_given;
    if parsed.window_shot.is_some()
        && (parsed.benchmark_frames.is_none() || parsed.offscreen.is_some())
    {
        bail!("--window-shot needs --benchmark in a window (not --offscreen)");
    }
    if let Some(path) = &parsed.image {
        if parsed.offscreen.is_none() {
            bail!("--image is only used together with --offscreen");
        }
        if parsed.image_format.is_none() && ImageFormat::from_path(path).is_none() {
            bail!("--image: name the file .png, .tif, .exr, .svg or .pdf, or give --image-format");
        }
        let format = parsed.image_format.or_else(|| ImageFormat::from_path(path));
        if parsed.render.on && format.is_some_and(ImageFormat::is_vector) {
            bail!("--render makes pictures: SVG and PDF images are drawn as shapes, not traced");
        }
    }
    if parsed.mode.key.is_some() {
        if parsed.open.is_none() {
            bail!("--mode needs a phonopy file: band.yaml, mesh.yaml or qpoints.yaml");
        }
        // A mode keeps the bonds of the cell at rest, and plays a period a
        // second unless told otherwise.
        parsed.playback.settings.keep_bonds = true;
        if !fps_given {
            parsed.playback.settings.fps = crate::modes::DEFAULT_FRAMES as f32;
        }
    } else if mode_flag {
        bail!("the --mode-… options are used with --mode");
    }
    check_video(&parsed, video_flag, frames_given)?;
    Ok(Command::Run(parsed))
}

/// What `--video` and `--save-trajectory` need.
fn check_video(parsed: &Args, video_flag: bool, frames_given: bool) -> Result<()> {
    let video = &parsed.video;
    if let Some(path) = &video.path {
        if parsed.offscreen.is_none() {
            bail!("--video is only used together with --offscreen");
        }
        let format = VideoFormat::from_path(path)
            .context("--video: name the file .mp4, .gif or .png (numbered frames)")?;
        if video.h264 && format != VideoFormat::Av1 {
            bail!("--video-codec h264 makes .mp4 files");
        }
        if video.h264 && !VideoFormat::H264.available() {
            bail!("--video-codec h264 needs ffmpeg on the path (https://ffmpeg.org)");
        }
    } else if video_flag {
        bail!("the --video-… options, --turntable and --time-label are used with --video");
    }
    if let Some(path) = &video.save_trajectory {
        if parsed.open.is_none() {
            bail!("--save-trajectory needs a trajectory file");
        }
        if parsed.offscreen.is_some() || video.path.is_some() {
            bail!("--save-trajectory saves and exits: give it without --offscreen or --video");
        }
        if crate::playback::TrajectoryOut::from_path(path).is_none() {
            bail!("--save-trajectory: name the file XDATCAR, .extxyz or .lammpstrj");
        }
    }
    if frames_given && video.path.is_none() && video.save_trajectory.is_none() {
        bail!("--frames is used with --video or --save-trajectory");
    }
    Ok(())
}

/// `F:L:N`: the first and last frames (from 1) and every how many; any
/// may be left out (`10:`, `:200`, `::5`, `7`).
fn parse_frames(text: &str) -> Result<(usize, Option<usize>, usize)> {
    let parts: Vec<&str> = text.split(':').map(str::trim).collect();
    if parts.len() > 3 {
        bail!("--frames: `{text}` is not FIRST:LAST:EVERY");
    }
    let number = |part: Option<&&str>| -> Result<Option<usize>> {
        match part.filter(|p| !p.is_empty()) {
            Some(p) => Ok(Some(parse_number(p, "--frames")?)),
            None => Ok(None),
        }
    };
    let first = number(parts.first())?.unwrap_or(1);
    let last = if parts.len() == 1 { Some(first) } else { number(parts.get(1))? };
    let every = number(parts.get(2))?.unwrap_or(1);
    if first == 0 || last == Some(0) || every == 0 {
        bail!("--frames counts from 1");
    }
    if last.is_some_and(|last| last < first) {
        bail!("--frames: the last frame comes before the first");
    }
    Ok((first, last, every))
}

/// `1=Ti,2=O`: the elements of atom types 1, 2, … (every type up to the
/// highest named).
fn parse_lammps_types(text: &str) -> Result<Vec<Element>> {
    let mut named = std::collections::BTreeMap::new();
    for pair in text.split(',').filter(|p| !p.trim().is_empty()) {
        let (t, symbol) = pair
            .split_once('=')
            .with_context(|| format!("--lammps-types: `{pair}` is not TYPE=ELEMENT"))?;
        let t: u32 = parse_number(t.trim(), "--lammps-types")?;
        if t == 0 {
            bail!("--lammps-types: atom types count from 1");
        }
        let element = Element::from_symbol(symbol.trim())
            .with_context(|| format!("--lammps-types: `{}` is not an element", symbol.trim()))?;
        named.insert(t, element);
    }
    let highest = named.keys().next_back().copied().context("--lammps-types needs a type")?;
    (1..=highest)
        .map(|t| {
            named.get(&t).copied().with_context(|| format!("--lammps-types: type {t} is missing"))
        })
        .collect()
}

fn parse_number<T: std::str::FromStr>(text: &str, name: &str) -> Result<T> {
    text.parse().ok().with_context(|| format!("{name}: `{text}` is not a valid number"))
}

/// Parses `LO:HI`, e.g. `-1:2`, with LO < HI and a range of at most 100 cells.
/// `1,1,1` or `1,-1,0:1.5`.
fn parse_plane(text: &str) -> Result<([i32; 3], f64)> {
    let (indices, at) = text.split_once(':').unwrap_or((text, "1"));
    let hkl: Vec<i32> =
        indices.split(',').map(|n| parse_number(n.trim(), "--plane")).collect::<Result<_>>()?;
    let Ok(hkl) = <[i32; 3]>::try_from(hkl) else {
        bail!("--plane needs three indices h,k,l, e.g. 1,1,0");
    };
    if hkl == [0; 3] {
        bail!("--plane: (0 0 0) is no plane");
    }
    Ok((hkl, parse_number(at.trim(), "--plane")?))
}

/// `LO:HI`, two finite numbers with LO < HI.
fn parse_value_range(text: &str, name: &str) -> Result<(f32, f32)> {
    let (lo, hi) =
        text.rsplit_once(':').with_context(|| format!("{name}: `{text}` is not LO:HI"))?;
    let lo: f32 = parse_number(lo.trim(), name)?;
    let hi: f32 = parse_number(hi.trim(), name)?;
    if !(lo.is_finite() && hi.is_finite()) || lo >= hi {
        bail!("{name}: `{text}` needs LO < HI");
    }
    Ok((lo, hi))
}

/// `B=CHGCAR_B:total`: a letter, a file (`.`: the open data) and maybe a
/// field. A colon starts the field only if no path separator follows it,
/// so `C:\data\CHGCAR` is a file.
/// `cell`, or `X,Y,Z[:R]`.
fn parse_integrate(text: &str) -> Result<IntegrateOver> {
    if text.trim().eq_ignore_ascii_case("cell") {
        return Ok(IntegrateOver::Atoms);
    }
    let (point, radius) = match text.split_once(':') {
        Some((point, radius)) => (point, Some(radius)),
        None => (text, None),
    };
    let coordinates: Vec<f64> =
        point.split(',').map(|x| parse_number(x.trim(), "--integrate")).collect::<Result<_>>()?;
    let [x, y, z] = coordinates[..] else {
        bail!("--integrate: `{text}` is not cell or X,Y,Z[:R]");
    };
    let radius = match radius {
        Some(r) => {
            let r: f64 = parse_number(r.trim(), "--integrate")?;
            if !(r > 0.0 && r <= 50.0) {
                bail!("--integrate: the radius must be more than 0 and at most 50 Å");
            }
            Some(r)
        }
        None => None,
    };
    Ok(IntegrateOver::Point([x, y, z], radius))
}

/// `cu`, `mo`, … (an anode's Kα), `xray:0.7093` or `neutron:1.54` (Å).
fn parse_beam(text: &str) -> Result<Source> {
    let text = text.trim();
    if let Some(anode) = Anode::from_name(text) {
        return Ok(Source::Anode(anode));
    }
    let (kind, wavelength) = text.split_once(':').with_context(|| {
        format!("--diffraction: `{text}` is not cu, mo, co, fe, cr, ag, xray:λ or neutron:λ")
    })?;
    let wavelength: f64 = parse_number(wavelength.trim(), "--diffraction")?;
    if !(0.1..=10.0).contains(&wavelength) {
        bail!("--diffraction: the wavelength must be 0.1 to 10 Å");
    }
    match kind.trim().to_ascii_lowercase().as_str() {
        "xray" | "x-ray" => Ok(Source::XRay(wavelength)),
        "neutron" | "neutrons" => Ok(Source::Neutron(wavelength)),
        other => bail!("--diffraction: `{other}` is not xray or neutron"),
    }
}

/// `Ti-O,O-O`: element pairs.
fn parse_pairs(text: &str) -> Result<Vec<(Element, Element)>> {
    text.split(',')
        .map(|pair| {
            let (a, b) = pair
                .split_once(['-', '–'])
                .with_context(|| format!("--rdf-pairs: `{pair}` is not two elements, e.g. Ti-O"))?;
            let element = |s: &str| {
                Element::from_symbol(s.trim())
                    .with_context(|| format!("--rdf-pairs: `{}` is not an element", s.trim()))
            };
            Ok((element(a)?, element(b)?))
        })
        .collect()
}

/// Face families from a file, or `h,k,l,energy/h,k,l,energy…`; with the
/// unit a file's header names.
fn parse_families(text: &str) -> Result<(Vec<SurfaceEnergy>, Option<EnergyUnit>)> {
    let path = std::path::Path::new(text);
    if path.is_file() {
        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("--wulff: reading {}", path.display()))?;
        let (families, unit) =
            parse_energies(&contents).with_context(|| format!("--wulff: {}", path.display()))?;
        return Ok((families, Some(unit)));
    }
    let lines = text.replace('/', "\n");
    let (families, _) = parse_energies(&lines).with_context(|| {
        format!("--wulff: `{text}` is neither a file nor h,k,l,energy/h,k,l,energy…")
    })?;
    Ok((families, None))
}

/// A plot's file: .svg, .pdf or .png.
fn parse_plot_path(text: &str, name: &str) -> Result<PathBuf> {
    let path = PathBuf::from(text);
    if PlotFormat::from_path(&path).is_none() {
        bail!("{name}: name the file .svg, .pdf or .png");
    }
    Ok(path)
}

fn parse_operand(text: &str) -> Result<(char, Option<PathBuf>, Option<String>)> {
    let (letter, source) =
        text.split_once('=').with_context(|| format!("--operand: `{text}` is not L=FILE"))?;
    let mut letters = letter.trim().chars();
    let (Some(letter), None) = (letters.next(), letters.next()) else {
        bail!("--operand: `{letter}` is not one letter");
    };
    if !letter.is_ascii_alphabetic() {
        bail!("--operand: `{letter}` is not a letter A to Z");
    }
    let source = source.trim();
    let (file, field) = match source.rsplit_once(':') {
        Some((file, field))
            if !field.contains(['/', '\\'])
                && !(file.len() == 1 && file.chars().all(|c| c.is_ascii_alphabetic())) =>
        {
            (file, Some(field.trim().to_owned()))
        }
        _ => (source, None),
    };
    if file.is_empty() {
        bail!("--operand: `{text}` names no file (. is the open data)");
    }
    let file = (file != ".").then(|| PathBuf::from(file));
    Ok((letter.to_ascii_uppercase(), file, field.filter(|f| !f.is_empty())))
}

/// `1,1,0`: three integers, not all zero.
fn parse_indices(text: &str, name: &str) -> Result<[i32; 3]> {
    let values: Vec<i32> =
        text.split(',').map(|n| parse_number(n.trim(), name)).collect::<Result<_>>()?;
    let Ok(indices) = <[i32; 3]>::try_from(values) else {
        bail!("{name} needs three integers, e.g. 1,1,0");
    };
    if indices == [0; 3] {
        bail!("{name}: 0,0,0 is no direction");
    }
    Ok(indices)
}

/// `moments`, `forces:2.5`: a column and an optional scale.
fn parse_vectors(text: &str) -> Result<(String, Option<f64>)> {
    let (name, scale) = match text.split_once(':') {
        Some((name, scale)) => (name, Some(parse_number::<f64>(scale.trim(), "--vectors")?)),
        None => (text, None),
    };
    if scale.is_some_and(|s| !(s > 0.0 && s.is_finite())) {
        bail!("--vectors: the scale must be positive");
    }
    let name = match name.trim() {
        "" => bail!("--vectors needs a column name, e.g. moments or forces"),
        "moments" => mergen3d_io::columns::MAGNETIC_MOMENT,
        other => other,
    };
    Ok((name.to_owned(), scale))
}

fn parse_range(text: &str) -> Result<(f64, f64)> {
    let (lo, hi) = text
        .split_once(':')
        .with_context(|| format!("--boundary: `{text}` is not LO:HI, like -1:2"))?;
    let lo: f64 = parse_number(lo.trim(), "--boundary")?;
    let hi: f64 = parse_number(hi.trim(), "--boundary")?;
    if !(lo < hi && hi - lo <= 100.0) {
        bail!("--boundary: `{text}` needs LO < HI, at most 100 apart");
    }
    Ok((lo, hi))
}

/// A number as typed: a decimal or a fraction such as `1/2` or `-1/3`.
fn parse_fraction(text: &str, name: &str) -> Result<f64> {
    let text = text.trim();
    let value = match text.split_once('/') {
        Some((p, q)) => parse_number::<f64>(p.trim(), name)? / parse_number::<f64>(q.trim(), name)?,
        None => parse_number(text, name)?,
    };
    if !value.is_finite() {
        bail!("{name}: `{text}` is not a finite number");
    }
    Ok(value)
}

/// Parses `N` comma-separated numbers or fractions.
fn parse_fractions<const N: usize>(text: &str, name: &str) -> Result<[f64; N]> {
    let numbers: Vec<f64> =
        text.split(',').map(|n| parse_fraction(n, name)).collect::<Result<_>>()?;
    <[f64; N]>::try_from(numbers)
        .ok()
        .with_context(|| format!("{name} needs {N} numbers separated by commas (`{text}`)"))
}

/// Parses a cell matrix: rows a′/b′/c′, e.g. `1,-1,0/1,1,0/0,0,1`.
fn parse_matrix(text: &str) -> Result<[[f64; 3]; 3]> {
    let rows: Vec<[f64; 3]> = text
        .split('/')
        .map(|row| parse_fractions::<3>(row, "--transform"))
        .collect::<Result<_>>()?;
    let Ok(matrix) = <[[f64; 3]; 3]>::try_from(rows) else {
        bail!("--transform needs three rows a′/b′/c′ such as 1,-1,0/1,1,0/0,0,1 (`{text}`)");
    };
    Ok(matrix)
}

/// Parses `MOL`, `MOL@SITE` or `MOL@SITE:N` (`--adsorb`).
fn parse_adsorb(text: &str) -> Result<EditArg> {
    let (molecule, at) = match text.rsplit_once('@') {
        Some((molecule, at)) => (molecule, Some(at)),
        None => (text, None),
    };
    if molecule.is_empty() {
        bail!("--adsorb needs a molecule, such as CO@top (`{text}`)");
    }
    let (site, number) = match at {
        None => (None, 1),
        Some(at) => {
            let (word, n) = at.split_once(':').unwrap_or((at, "1"));
            let word = word.to_lowercase();
            if !["top", "bridge", "hollow", "fcc", "hcp"].contains(&word.as_str()) {
                bail!("--adsorb: `{word}` is not top, bridge, hollow, fcc or hcp");
            }
            let n: usize = parse_number(n, "--adsorb")?;
            if n == 0 {
                bail!("--adsorb: sites count from 1");
            }
            (Some(word), n)
        }
    };
    Ok(EditArg::Adsorb { molecule: molecule.to_owned(), site, number, height: None, turn: 0.0 })
}

/// Parses `FROM:TO:N` (`--substitute`, `substitute` true) or `FROM:N`
/// (`--vacancy`); N is a count or a percentage (`10%`).
fn parse_dope(text: &str, substitute: bool) -> Result<EditArg> {
    let name = if substitute { "--substitute" } else { "--vacancy" };
    let parts: Vec<&str> = text.split(':').map(str::trim).collect();
    let (from, to, amount) = match (substitute, &parts[..]) {
        (true, [from, to, amount]) => {
            let element = Element::from_symbol(to)
                .filter(|e| !e.is_dummy())
                .with_context(|| format!("{name}: `{to}` is not an element"))?;
            (*from, Some(element), *amount)
        }
        (false, [from, amount]) => (*from, None, *amount),
        _ if substitute => bail!("{name} needs FROM:TO:N, e.g. Ti:Nb:2 or Ti:Nb:10%"),
        _ => bail!("{name} needs FROM:N, e.g. O:2 or O:5%"),
    };
    if from.is_empty() {
        bail!("{name}: name the element, site or `selection` to choose from");
    }
    let amount = match amount.strip_suffix('%') {
        Some(percent) => {
            let p: f64 = parse_number(percent.trim(), name)?;
            if !(p > 0.0 && p <= 100.0) {
                bail!("{name}: the percentage must be above 0 and at most 100");
            }
            Amount::Percent(p)
        }
        None => {
            let n: usize = parse_number(amount, name)?;
            if n == 0 {
                bail!("{name}: the count must be at least 1");
            }
            Amount::Count(n)
        }
    };
    Ok(EditArg::Dope { from: from.to_owned(), to, amount })
}

/// Parses `N` (N × N × N cells) or `AxBxC`, e.g. `2x4x3`.
fn parse_cells(text: &str) -> Result<Cells> {
    let counts: Vec<&str> = text.split(['x', 'X', '×']).map(str::trim).collect();
    let counts: Vec<u32> =
        counts.iter().map(|n| parse_number(n, "--supercell")).collect::<Result<_>>()?;
    let cells = match counts[..] {
        [n] => [n; 3],
        [a, b, c] => [a, b, c],
        _ => bail!("--supercell: `{text}` is neither N nor AxBxC (like 2x4x3)"),
    };
    if cells.iter().any(|n| !(1..=MAX_SUPERCELL).contains(n)) {
        bail!("--supercell: each count must be between 1 and {MAX_SUPERCELL}");
    }
    Ok(cells)
}

/// Parses `RRGGBB` (an optional leading `#` is allowed).
fn parse_hex_color(text: &str) -> Result<[u8; 3]> {
    let hex = text.trim_start_matches('#');
    let channel = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .with_context(|| format!("--background: `{text}` is not a color like ffffff"))
    };
    if hex.len() != 6 {
        bail!("--background: `{text}` is not a color like ffffff");
    }
    Ok([channel(0)?, channel(2)?, channel(4)?])
}

/// Parses `WIDTHxHEIGHT`, e.g. `2560x1440`.
fn parse_size(text: &str) -> Result<(u32, u32)> {
    let (w, h) = text
        .split_once(['x', 'X'])
        .with_context(|| format!("`{text}` is not a size like 1920x1080"))?;
    let w: u32 = parse_number(w, "width")?;
    let h: u32 = parse_number(h, "height")?;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        bail!("size {w}x{h} is out of range (1..=16384)");
    }
    Ok((w, h))
}

/// A structure drawn over the first, from `--phase`.
#[derive(Clone, Debug, PartialEq)]
pub struct PhaseArg {
    pub path: PathBuf,
    /// Fractional coordinates of the first cell (Å without one).
    pub origin: [f64; 3],
    pub style: Option<AtomStyle>,
}

/// `FILE[@X,Y,Z][:STYLE]`: a file, where its origin goes and its style.
fn parse_phase(text: &str) -> Result<PhaseArg> {
    // A colon belongs to the path (C:\...) unless a style follows it.
    let (text, style) = match text.rsplit_once(':') {
        Some((rest, name)) => match parse_style(name) {
            Ok(style) => (rest, Some(style)),
            Err(_) => (text, None),
        },
        None => (text, None),
    };
    if let Some((file, at)) = text.rsplit_once('@') {
        let numbers: Vec<f64> = at
            .split(',')
            .map(|n| n.trim().parse::<f64>())
            .collect::<Result<_, _>>()
            .unwrap_or_default();
        if let [x, y, z] = numbers[..] {
            return Ok(PhaseArg { path: PathBuf::from(file), origin: [x, y, z], style });
        }
        if !file.is_empty() && at.contains(',') {
            bail!("--phase: `{at}` is not a position X,Y,Z, e.g. a.cif@0.5,0,0");
        }
    }
    Ok(PhaseArg { path: PathBuf::from(text), origin: [0.0; 3], style })
}

fn parse_add(text: &str) -> Result<EditArg> {
    let usage = "--add needs EL@X,Y,Z, e.g. O@0.5,0.5,0";
    let (symbol, at) = text.split_once('@').context(usage)?;
    let element = Element::from_symbol(symbol)
        .filter(|e| !e.is_dummy())
        .with_context(|| format!("--add: `{symbol}` is not an element"))?;
    let numbers: Vec<f64> =
        at.split(',').map(|n| parse_number(n.trim(), "--add")).collect::<Result<_>>()?;
    let [x, y, z] = numbers[..] else { bail!(usage) };
    if !(x.is_finite() && y.is_finite() && z.is_finite()) {
        bail!("--add: the position must be finite");
    }
    Ok(EditArg::Add(element, [x, y, z]))
}

fn parse_turn(text: &str) -> Result<EditArg> {
    let usage = "--turn needs DEG:AXIS, an angle and x, y, z, a, b or c, e.g. 90:z";
    let (degrees, axis) = text.split_once(':').context(usage)?;
    let degrees: f64 = parse_number(degrees.trim(), "--turn")?;
    if !degrees.is_finite() {
        bail!("--turn: the angle must be finite");
    }
    let names = ["x", "y", "z", "a", "b", "c"];
    let index = names.iter().position(|n| n.eq_ignore_ascii_case(axis.trim())).context(usage)?;
    Ok(EditArg::Turn { degrees, axis: index % 3, lattice: index >= 3 })
}

fn parse_style(name: &str) -> Result<AtomStyle> {
    AtomStyle::from_name(name)
        .with_context(|| format!("`{name}` is not ball, space, poly, wire or stick"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_parse_in_order() {
        let Command::Run(args) = run(&[
            "--edit",
            "--select",
            "O1",
            "--move",
            "0, 0,0.5",
            "--turn",
            "90:B",
            "--no-symmetry",
            "--save-structure",
            "out.cif",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert!(args.edit && !args.keep_symmetry);
        assert_eq!(
            args.edits,
            vec![
                EditArg::Move([0.0, 0.0, 0.5]),
                EditArg::Turn { degrees: 90.0, axis: 1, lattice: true }
            ]
        );
        assert_eq!(args.save_structure.as_deref(), Some(std::path::Path::new("out.cif")));
        assert!(run(&["--move", "1,2"]).is_err());
        assert!(run(&["--turn", "90"]).is_err());
        assert!(run(&["--turn", "90:w"]).is_err());
        let Command::Run(args) =
            run(&["--element", "fe", "--delete", "--add", "O@0.5,0.5,0"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(
            args.edits,
            vec![
                EditArg::Element(Element::from_symbol("Fe").unwrap()),
                EditArg::Delete,
                EditArg::Add(Element::O, [0.5, 0.5, 0.0])
            ]
        );
        assert!(run(&["--add", "Qq@0,0,0"]).is_err());
        assert!(run(&["--element", "X"]).is_err());
        let Command::Run(args) = run(&[
            "--new",
            "crystal",
            "--cell",
            "5.64,5.64,5.64,90,90,90",
            "--space-group",
            "Fm-3m",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.new, Some(true));
        assert_eq!(
            args.edits,
            vec![
                EditArg::Cell([5.64, 5.64, 5.64, 90.0, 90.0, 90.0]),
                EditArg::SpaceGroup("Fm-3m".into())
            ]
        );
        assert!(run(&["--cell", "1,2,3"]).is_err());
        let Command::Run(args) = run(&["--fix", "xZ", "--fix", "none"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.edits, vec![EditArg::Fix([true, false, true]), EditArg::Fix([false; 3])]);
        assert!(run(&["--fix", "w"]).is_err());
        assert!(run(&["--new", "polymer"]).is_err());
        assert!(run(&["--new", "molecule", "a.cif"]).is_err());
    }

    #[test]
    fn video_options_parse() {
        let Command::Run(args) = run(&[
            "run.xdatcar",
            "--offscreen",
            "640x480",
            "--video",
            "run.mp4",
            "--video-size",
            "1281x721",
            "--video-fps",
            "24",
            "--frames",
            "10:200:5",
            "--turntable",
            "360",
            "--time-label",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let (path, settings) = args.video.settings((640, 480)).unwrap();
        assert_eq!(path, PathBuf::from("run.mp4"));
        assert_eq!(settings.format, VideoFormat::Av1);
        // MP4 sides are made even.
        assert_eq!((settings.width, settings.height, settings.fps), (1280, 720, 24));
        assert_eq!((settings.first, settings.last, settings.every), (10, 200, 5));
        assert!(settings.time_label);
        assert_eq!(args.video.turntable, 360.0);
        assert_eq!(parse_frames("::2").unwrap(), (1, None, 2));
        assert_eq!(parse_frames("7").unwrap(), (7, Some(7), 1));
        assert_eq!(parse_frames("3:").unwrap(), (3, None, 1));
        assert!(parse_frames("0:5").is_err() && parse_frames("5:2").is_err());
        assert!(parse_frames("1:2:3:4").is_err());
        // --video needs --offscreen and a known extension; its options need it.
        assert!(run(&["a.xyz", "--video", "a.mp4"]).is_err());
        assert!(run(&["a.xyz", "--offscreen", "64x64", "--video", "a.avi"]).is_err());
        assert!(run(&["a.xyz", "--turntable", "90"]).is_err());
        assert!(run(&["a.xyz", "--frames", "1:5"]).is_err());
        let Command::Run(saving) =
            run(&["a.lammpstrj", "--save-trajectory", "out.extxyz", "--frames", "::10"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(saving.video.saved(false).frames(35), [0, 10, 20, 30]);
        assert!(run(&["--save-trajectory", "out.extxyz"]).is_err());
        assert!(run(&["a.xyz", "--save-trajectory", "out.cif"]).is_err());
    }

    #[test]
    fn mode_options_parse() {
        let Command::Run(args) = run(&[
            "band.yaml",
            "--mode",
            "3:4",
            "--mode-amplitude",
            "0.25",
            "--mode-phase",
            "-90",
            "--mode-frames",
            "48",
            "--mode-supercell",
            "2x1x3",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.mode.key, Some(crate::modes::ModeKey { q: 2, band: 3 }));
        let s = &args.mode.settings;
        assert_eq!((s.amplitude, s.phase, s.frames, s.multiples), (0.25, -90.0, 48, [2, 1, 3]));
        // A mode keeps the bonds of its cell at rest and plays a period a second.
        assert!(args.playback.settings.keep_bonds);
        assert_eq!(args.playback.settings.fps, 30.0);
        let Command::Run(args) = run(&["band.yaml", "--mode", "1:1", "--fps", "12"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(args.playback.settings.fps, 12.0);
        assert!(run(&["--mode", "1:1"]).is_err());
        assert!(run(&["band.yaml", "--mode", "0:1"]).is_err());
        assert!(run(&["band.yaml", "--mode-amplitude", "0.2"]).is_err());
        assert!(run(&["band.yaml", "--mode", "1:1", "--mode-amplitude", "9"]).is_err());
        assert!(run(&["band.yaml", "--mode", "1:1", "--mode-frames", "2"]).is_err());
        assert!(run(&["band.yaml", "--mode", "1:1", "--mode-supercell", "2x2"]).is_err());
    }

    #[test]
    fn playback_options_parse() {
        let Command::Run(args) = run(&[
            "--frame",
            "12",
            "--play",
            "--fps",
            "24",
            "--repeat",
            "bounce",
            "--between",
            "3",
            "--dt",
            "0.5",
            "--unwrap",
            "--keep-bonds",
            "--trail",
            "40",
            "--lammps-types",
            "2=o, 1=Ti",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let p = &args.playback;
        assert_eq!(p.frame, Some(11));
        assert!(p.play);
        let s = &p.settings;
        assert_eq!((s.fps, s.repeat, s.between, s.dt_fs), (24.0, Repeat::Bounce, 3, 0.5));
        assert!(s.unwrap && s.keep_bonds && s.trails);
        assert_eq!(s.trail_length, 40);
        assert_eq!(args.lammps_types, vec![Element::from_symbol("Ti").unwrap(), Element::O]);
        assert!(run(&["--frame", "0"]).is_err());
        assert!(run(&["--fps", "0"]).is_err());
        assert!(run(&["--repeat", "forever"]).is_err());
        assert!(run(&["--between", "10"]).is_err());
        assert!(run(&["--trail", "0"]).is_err());
        assert!(run(&["--dt", "-1"]).is_err());
        // Every type up to the highest must be named.
        assert!(run(&["--lammps-types", "1=Ti,3=O"]).is_err());
        assert!(run(&["--lammps-types", "0=Ti"]).is_err());
        assert!(run(&["--lammps-types", "1=Qq"]).is_err());
        let Command::Run(args) = run(&[]).unwrap() else { panic!("expected Run") };
        assert_eq!(args.playback, PlaybackArgs::default());
    }

    #[test]
    fn cell_and_doping_options_parse_in_order() {
        let Command::Run(args) = run(&[
            "--supercell",
            "2x2x1",
            "--transform",
            "1,-1,0/1,1,0/0,0,1",
            "--origin",
            "1/2,0,0",
            "--reduce",
            "Niggli",
            "--strain",
            "1,1,-0.5",
            "--strain-tensor",
            "0,0,0,0,0,1",
            "--substitute",
            "Ti:Nb:10%",
            "--vacancy",
            "O1:2",
            "--spread",
            "--seed",
            "7",
            "--sort-atoms",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.supercell, [2, 2, 1]);
        assert_eq!(
            args.edits,
            vec![
                EditArg::Supercell([2, 2, 1]),
                EditArg::Transform {
                    matrix: [[1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    origin: [0.5, 0.0, 0.0]
                },
                EditArg::Reduce(ReduceArg::Niggli),
                EditArg::Strain([1.0, 1.0, -0.5]),
                EditArg::StrainTensor([0.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
                EditArg::Dope {
                    from: "Ti".into(),
                    to: Element::from_symbol("Nb"),
                    amount: Amount::Percent(10.0)
                },
                EditArg::Dope { from: "O1".into(), to: None, amount: Amount::Count(2) },
                EditArg::SortAtoms,
            ]
        );
        assert!(args.spread);
        assert_eq!(args.seed, 7);
        for bad in [
            &["--origin", "0,0,0"][..],
            &["--transform", "1,0,0/0,1,0"],
            &["--transform", "1,0,0/0,1,0/0,0,q"],
            &["--reduce", "minimal"],
            &["--strain", "1,2"],
            &["--substitute", "Ti:Qq:1"],
            &["--substitute", "Ti:Nb:0"],
            &["--substitute", "Ti:2"],
            &["--vacancy", "O:150%"],
            &["--vacancy", ":2"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    fn run(args: &[&str]) -> Result<Command> {
        parse(args.iter().map(ToString::to_string))
    }

    #[test]
    fn path_tracing_options_parse() {
        let Command::Run(args) = run(&[
            "--render",
            "--samples",
            "64",
            "--bounces",
            "4",
            "--environment",
            "sky",
            "--no-denoise",
            "--aperture",
            "0.2",
            "--focus",
            "30",
        ])
        .unwrap() else {
            panic!("expected a run")
        };
        assert!(args.render.on);
        let options = args.render_options(&RenderOptions::default()).unwrap();
        assert_eq!((options.samples, options.bounces), (64, 4));
        assert_eq!(options.lighting.environment, Environment::Sky);
        assert!(!options.denoise && options.depth_of_field);
        assert_eq!((options.aperture, options.focus), (0.2, Some(30.0)));
        // Unset options keep the window's.
        let Command::Run(plain) = run(&[]).unwrap() else { panic!("expected a run") };
        assert_eq!(
            plain.render_options(&RenderOptions::default()).unwrap(),
            RenderOptions::default()
        );
        for bad in [
            &["--samples", "0"][..],
            &["--bounces", "40"],
            &["--aperture", "-1"],
            &["--focus", "0"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
        let Command::Run(missing) = run(&["--environment", "no/such.hdr"]).unwrap() else {
            panic!("expected a run")
        };
        assert!(missing.render_options(&RenderOptions::default()).is_err());
    }

    #[test]
    fn md_options_parse() {
        let Command::Run(args) = run(&[
            "run.traj",
            "--md",
            "t.csv",
            "--md-plot",
            "t.svg",
            "--md-range",
            "1:7.5",
            "--msd",
            "m.csv",
            "--msd-plot",
            "m.pdf",
            "--msd-directions",
            "plane",
            "--msd-start",
            "first",
            "--md-rdf",
            "r.csv",
            "--md-rdf-plot",
            "r.png",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let a = &args.analysis;
        assert_eq!(a.md_range, Some([1.0, 7.5]));
        assert_eq!(a.msd_directions, Some(Directions::Plane));
        assert_eq!(a.msd_start, Some(Start::First));
        assert!(a.writes_md() && !a.writes());
        assert_eq!(a.view(), Some(crate::analysis::View::Md));
        for wrong in [
            &["--md-range", "7"][..],
            &["--md-range", "7:1"],
            &["--md-range", "-1:1"],
            &["--md-plot", "t.csv"],
            &["--msd-directions", "up"],
            &["--msd-start", "last"],
        ] {
            assert!(run(wrong).is_err(), "{wrong:?}");
        }
        // Setting the range alone shows the run but writes nothing.
        let Command::Run(args) = run(&["--md-range", "0:1"]).unwrap() else { panic!("Run") };
        assert!(!args.analysis.writes_md());
        assert_eq!(args.analysis.view(), Some(crate::analysis::View::Md));
    }

    #[test]
    fn steps_options_parse() {
        let words = ["OUTCAR", "--steps", "s.csv", "--steps-plot", "s.pdf", "--tab", "calculation"];
        let Command::Run(args) = run(&words).unwrap() else { panic!("expected Run") };
        assert!(args.analysis.writes_steps() && !args.analysis.writes());
        assert_eq!(args.tab.as_deref(), Some("calculation"));
        assert!(run(&["--steps-plot", "s.csv"]).is_err());
        assert!(run(&["--steps"]).is_err());
    }

    #[test]
    fn analysis_options_parse() {
        let Command::Run(args) = run(&[
            "--sites",
            "s.csv",
            "--gga",
            "--rdf-max",
            "12",
            "--rdf-sigma",
            "0",
            "--rdf-pairs",
            "Ti-O,O–O",
            "--rdf-n",
            "--rdf-plot",
            "r.svg",
            "--wulff",
            "1,0,0,1.2/1,1,1,0.9",
            "--wulff-unit",
            "eV",
            "--wulff-plot",
            "w.png",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let a = &args.analysis;
        assert!(a.gga && a.rdf_running && a.writes());
        assert_eq!((a.rdf_settings.r_max, a.rdf_settings.sigma), (12.0, 0.0));
        let el = |s| Element::from_symbol(s).unwrap();
        assert_eq!(a.rdf_pairs, [(el("Ti"), el("O")), (el("O"), el("O"))]);
        assert_eq!(
            a.wulff,
            [
                SurfaceEnergy { hkl: [1, 0, 0], energy: 1.2 },
                SurfaceEnergy { hkl: [1, 1, 1], energy: 0.9 }
            ]
        );
        assert_eq!(a.wulff_unit, Some(EnergyUnit::ElectronVoltsPerSquareAngstrom));
        // The panel opens on the view the options are about.
        use crate::analysis::View;
        assert_eq!(a.view(), Some(View::Wulff));
        let view = |args: &[&str]| match run(args).unwrap() {
            Command::Run(args) => args.analysis.view(),
            _ => panic!("expected Run"),
        };
        assert_eq!(view(&["--rdf-max", "8", "--sites", "s.csv"]), Some(View::Rdf));
        assert_eq!(view(&["--gga"]), Some(View::Sites));
        assert_eq!(view(&["--tab", "analysis"]), None);
        for bad in [
            &["--rdf-max", "0.5"][..],
            &["--rdf-pairs", "Ti"],
            &["--rdf-pairs", "Ti-Xq"],
            &["--rdf-plot", "r.txt"],
            &["--wulff", "1,0,0"],
            &["--wulff-unit", "kcal"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn diffraction_options_parse() {
        let Command::Run(args) = run(&[
            "--diffraction",
            "MO",
            "--no-alpha2",
            "--two-theta",
            "10:120",
            "--no-thermal",
            "--caglioti",
            "0.004,-0.002,0.004",
            "--eta",
            "0.3",
            "--step",
            "0.02",
            "--peaks",
            "p.csv",
            "--powder-plot",
            "p.pdf",
            "--zone",
            "1,1,0",
            "--voltage",
            "300",
            "--saed-plot",
            "e.png",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let d = &args.diffraction;
        assert_eq!(d.inputs.source, Source::Anode(Anode::Mo));
        assert!(!d.inputs.doublet && !d.inputs.thermal && !d.inputs.saed.thermal);
        assert_eq!(d.inputs.two_theta, [10.0, 120.0]);
        assert_eq!(
            d.shape,
            Shape { width: Width::Caglioti { u: 0.004, v: -0.002, w: 0.004 }, eta: 0.3 }
        );
        assert_eq!(d.step, 0.02);
        assert_eq!((d.inputs.saed.zone, d.inputs.saed.voltage), ([1, 1, 0], 300.0));
        assert!(d.writes_powder() && d.writes_electron() && d.pattern.is_none());
        let Command::Run(args) = run(&["--diffraction", "neutron:1.594", "--fwhm", "0.2"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(args.diffraction.inputs.source, Source::Neutron(1.594));
        assert_eq!(args.diffraction.shape.width, Width::Constant(0.2));
        assert!(!args.diffraction.writes_powder() && !args.diffraction.writes_electron());
        assert_eq!(run(&[]).unwrap(), Command::Run(Args::default()));
        for bad in [
            &["--diffraction", "w"][..],
            &["--diffraction", "xray"],
            &["--diffraction", "gamma:1"],
            &["--diffraction", "xray:0.01"],
            &["--two-theta", "90:10"],
            &["--two-theta", "10:190"],
            &["--fwhm", "0"],
            &["--eta", "1.5"],
            &["--caglioti", "1,2"],
            &["--powder-plot", "p.jpg"],
            &["--zone", "0,0,0"],
            &["--voltage", "0"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn surface_options_parse_onto_their_edits() {
        let Command::Run(args) = run(&[
            "--slab",
            "1-10",
            "--layers",
            "5",
            "--termination",
            "2",
            "--same-faces",
            "--fix-bottom",
            "2",
            "--vacuum",
            "12",
            "--select-below",
            "4.5",
            "--interface",
            "film.cif",
            "--interface-match",
            "3",
            "--interface-strain",
            "both",
            "--match-tolerance",
            "1.5",
            "--vacuum",
            "20",
            "--adsorb",
            "CO@fcc:2",
            "--adsorb-height",
            "1.9",
            "--adsorb",
            "OH",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let spec = SlabSpec {
            thickness: Thickness::Layers(5),
            vacuum: 12.0,
            same_faces: true,
            fix_bottom: 2,
            ..SlabSpec::default()
        };
        let options = MatchOptions { length_tolerance: 0.015, ..MatchOptions::default() };
        let interface =
            InterfaceSpec { vacuum: 20.0, strain: StrainOn::Both, ..Default::default() };
        assert_eq!(
            args.edits,
            vec![
                EditArg::Slab { hkl: [1, -1, 0], spec, termination: Some(1) },
                EditArg::SelectBelow(4.5),
                EditArg::Interface {
                    film: PathBuf::from("film.cif"),
                    choice: 3,
                    options,
                    spec: interface
                },
                EditArg::Adsorb {
                    molecule: "CO".into(),
                    site: Some("fcc".into()),
                    number: 2,
                    height: Some(1.9),
                    turn: 0.0
                },
                EditArg::Adsorb {
                    molecule: "OH".into(),
                    site: None,
                    number: 1,
                    height: None,
                    turn: 0.0
                },
            ]
        );
        for bad in [
            &["--layers", "3"][..],
            &["--slab", "0,0,0"],
            &["--slab", "1,1"],
            &["--slab", "1,1,0", "--layers", "0"],
            &["--slab", "1,1,0", "--termination", "0"],
            &["--vacuum", "10"],
            &["--interface-gap", "2"],
            &["--interface", "f.cif", "--interface-strain", "top"],
            &["--adsorb", "CO@ontop"],
            &["--adsorb", "CO@top:0"],
            &["--adsorb", "@top"],
            &["--adsorb-turn", "30"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn no_arguments_gives_defaults() {
        assert_eq!(run(&[]).unwrap(), Command::Run(Args::default()));
    }

    #[test]
    fn planes_and_hydrogen_bonds_parse() {
        let Command::Run(args) =
            run(&["--plane", "1,1,1:1.5", "--plane", "1, -1, 0", "--hbonds", "--style", "poly"])
                .unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(args.planes, [([1, 1, 1], 1.5), ([1, -1, 0], 1.0)]);
        assert!(args.hydrogen_bonds);
        assert_eq!(args.style, AtomStyle::Polyhedral);
        let Command::Run(args) = run(&["--ellipsoids", "30"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.ellipsoids, Some(0.3));
        assert!(run(&["--ellipsoids", "100"]).is_err());
        assert!(run(&["--plane", "0,0,0"]).is_err());
        assert!(run(&["--plane", "1,1"]).is_err());
        assert!(run(&["--plane", "1,1,1:x"]).is_err());
        let Command::Run(args) = run(&["--vectors", "moments"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.vectors, Some(("magnetic_moment".to_owned(), None)));
        let Command::Run(args) = run(&["--vectors", "forces:2.5"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.vectors, Some(("forces".to_owned(), Some(2.5))));
        assert!(run(&["--vectors", "forces:-1"]).is_err());
        assert!(run(&["--vectors", ":1"]).is_err());
        let Command::Run(args) =
            run(&["--measure", "0,1", "--measure", "3, 4, 5", "--normal", "1,1,1"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(args.measure, [vec![0, 1], vec![3, 4, 5]]);
        assert_eq!(args.view, Some(ViewDirection::Normal([1, 1, 1])));
        let cubic =
            mergen3d_core::Lattice::from_parameters(mergen3d_core::LatticeParameters::cubic(4.0))
                .unwrap();
        let normal = args.view_direction(Some(&cubic)).unwrap();
        assert!((normal.normalize() - glam::Vec3::ONE.normalize()).length() < 1e-6);
        assert!(run(&["--measure", "1"]).is_err());
        assert!(run(&["--measure", "1,2,3,4,5"]).is_err());
        assert!(run(&["--along", "0,0,0"]).is_err());
        assert!(run(&["--along", "1,0"]).is_err());
    }

    #[test]
    fn isosurface_options_parse() {
        let Command::Run(args) = run(&[
            "CHGCAR",
            "--isosurface",
            "0.05, 0.2",
            "--iso-field",
            "up",
            "--iso-opacity",
            "1",
            "--color-by",
            "LOCPOT",
            "--color-scale",
            "Heat",
            "--color-range",
            "-2.5:1e-1",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let iso = args.isosurfaces;
        assert_eq!(iso.levels, [0.05, 0.2]);
        assert_eq!(iso.field.as_deref(), Some("up"));
        assert_eq!(iso.opacity, Some(1.0));
        assert_eq!(iso.color_by.as_deref(), Some("LOCPOT"));
        assert_eq!(iso.gradient, Some(Gradient::Heat));
        assert_eq!(iso.color_range, Some((-2.5, 0.1)));
        assert!(!iso.hide);
        let Command::Run(args) = run(&["--no-isosurfaces"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(args.isosurfaces.hide);
        assert!(run(&["--isosurface", "0.1,x"]).is_err());
        assert!(run(&["--isosurface", "inf"]).is_err());
        assert!(run(&["--iso-opacity", "1.5"]).is_err());
        assert!(run(&["--color-scale", "jet"]).is_err());
        assert!(run(&["--color-range", "1:1"]).is_err());
        assert!(run(&["--color-range", "1"]).is_err());
    }

    #[test]
    fn volume_options_parse() {
        use crate::volume_render::OpacityShape;
        let Command::Run(args) = run(&[
            "CHGCAR",
            "--volume-field",
            "magnetization",
            "--volume-range",
            "-0.02:0.02",
            "--volume-linear",
            "--volume-colors",
            "viridis",
            "--volume-opacity",
            "valley",
            "--volume-density",
            "0.8",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(
            args.volume,
            VolumeArgs {
                show: true,
                field: Some("magnetization".into()),
                range: Some((-0.02, 0.02)),
                logarithmic: Some(false),
                gradient: Some(Gradient::Viridis),
                shape: Some(OpacityShape::Valley),
                density: Some(0.8),
            }
        );
        let Command::Run(args) = run(&["--volume"]).unwrap() else { panic!("expected Run") };
        assert!(args.volume.show && args.volume.field.is_none());
        for bad in [
            &["--volume-range", "1:0"][..],
            &["--volume-colors", "jet"],
            &["--volume-opacity", "spike"],
            &["--volume-density", "2"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn integral_options_parse() {
        let Command::Run(args) =
            run(&["CHGCAR", "--integrate", "cell", "--radii", "Fe=1.3, O=0.8"]).unwrap()
        else {
            panic!("expected Run");
        };
        let element = |s| mergen3d_core::Element::from_symbol(s).unwrap();
        assert_eq!(args.integrals.over, Some(IntegrateOver::Atoms));
        assert_eq!(args.integrals.radii, [(element("Fe"), 1.3), (element("O"), 0.8)]);
        let Command::Run(args) = run(&["--integrate", "0.5,0.5,0:1.5"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.integrals.over, Some(IntegrateOver::Point([0.5, 0.5, 0.0], Some(1.5))));
        let Command::Run(args) = run(&["--integrate", "0,0,0"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.integrals.over, Some(IntegrateOver::Point([0.0; 3], None)));
        for bad in [
            &["--integrate", "atoms"][..],
            &["--integrate", "0,0"],
            &["--integrate", "0,0,0:0"],
            &["--radii", "Fe"],
            &["--radii", "Qq=1"],
            &["--radii", "Fe=-1"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn arithmetic_options_parse() {
        let Command::Run(args) = run(&[
            "CHGCAR",
            "--formula",
            "diff = A - B - c",
            "--operand",
            "b=CHGCAR_B",
            "--operand",
            "C=C:\\data\\CHGCAR",
            "--operand",
            "D=parts/CHGCAR:magnetization",
            "--operand",
            "E=.:up",
            "--show",
            "arithmetic",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let a = &args.arithmetic;
        assert_eq!(a.formulas, [("diff".to_owned(), "A - B - c".to_owned())]);
        let path = |p: &str| Some(PathBuf::from(p));
        assert_eq!(
            a.operands,
            [
                ('B', path("CHGCAR_B"), None),
                ('C', path("C:\\data\\CHGCAR"), None),
                ('D', path("parts/CHGCAR"), Some("magnetization".to_owned())),
                ('E', None, Some("up".to_owned())),
            ]
        );
        for bad in [
            &["--formula", "A-B"][..],
            &["--formula", "=A"],
            &["--formula", "x=A+"],
            &["--operand", "AB=x"],
            &["--operand", "1=x"],
            &["--operand", "B"],
            &["--operand", "B="],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn slice_options_parse() {
        let Command::Run(args) = run(&[
            "CHGCAR",
            "--slice",
            "1,1,0",
            "--slice",
            "0,0,1:0.25",
            "--slice-atoms",
            "1, 2,5",
            "--slice-field",
            "magnetization",
            "--slice-scale",
            "spectrum",
            "--slice-range",
            "1e-3:2",
            "--slice-log",
            "--contours",
            "0",
            "--slice-opacity",
            "0.5",
            "--map-image",
            "map.png",
            "--tab",
            "map",
            "--show",
            "slices",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        let s = &args.slices;
        assert_eq!(s.planes, [([1, 1, 0], None), ([0, 0, 1], Some(0.25))]);
        assert_eq!(s.atoms, [[1, 2, 5]]);
        assert_eq!(s.field.as_deref(), Some("magnetization"));
        assert_eq!(s.gradient, Some(Gradient::Spectrum));
        assert_eq!(s.range, Some((1e-3, 2.0)));
        assert_eq!((s.logarithmic, s.contours, s.opacity), (Some(true), Some(0), Some(0.5)));
        assert_eq!(s.map_image.as_deref(), Some(std::path::Path::new("map.png")));
        for bad in [
            &["--slice", "0,0,0"][..],
            &["--slice", "1,1"],
            &["--slice", "1,0,0:x"],
            &["--slice-atoms", "1,2"],
            &["--slice-atoms", "0,1,2"],
            &["--slice-scale", "jet"],
            &["--slice-range", "2:1"],
            &["--contours", "100"],
            &["--slice-opacity", "2"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn benchmark_options_parse() {
        let Command::Run(args) = run(&[
            "--supercell",
            "59",
            "--benchmark",
            "600",
            "--no-vsync",
            "--screenshot",
            "a.png",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.supercell, [59; 3]);
        assert_eq!(args.benchmark_frames, Some(600));
        assert!(!args.vsync);
        assert_eq!(args.screenshot, Some(PathBuf::from("a.png")));
    }

    #[test]
    fn look_options_parse() {
        let Command::Run(args) =
            run(&["--lighting", "Stylized", "--style", "stick", "--zoom", "2.5"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(args.lighting, Lighting::Stylized);
        assert_eq!(args.stylize, Stylize::Toon);
        assert_eq!(args.style, AtomStyle::Stick);
        assert_eq!(args.zoom, 2.5);
        assert!(run(&["--lighting", "flat"]).is_err());
        let Command::Run(args) = run(&["--lighting", "pastel", "--pastel", "0.3"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(
            (args.lighting, args.stylize, args.pastel),
            (Lighting::Stylized, Stylize::Pastel, 0.3)
        );
        assert!(run(&["--pastel", "1.5"]).is_err());
        assert!(run(&["--style", "cartoon"]).is_err());
        assert!(run(&["--zoom", "0"]).is_err());
        let Command::Run(args) = run(&["--background", "#FF8000"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.background, Some([255, 128, 0]));
        assert!(run(&["--background", "fff"]).is_err());
        assert!(run(&["--background", "gg0000"]).is_err());
        let Command::Run(args) = run(&["--tab", "Symmetry", "--filter", "O z>0.5"]).unwrap() else {
            panic!()
        };
        assert_eq!(
            (args.tab.as_deref(), args.filter.as_deref()),
            (Some("symmetry"), Some("O z>0.5"))
        );
        assert!(run(&["--tab", "nowhere"]).is_err());
        let Command::Run(args) = run(&["--select", "Ti1", "--labels", "Selected"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!((args.select.as_deref(), args.labels), (Some("Ti1"), LabelMode::Selected));
        assert!(run(&["--labels", "some"]).is_err());
    }

    #[test]
    fn drawing_options_parse() {
        let Command::Run(args) = run(&[
            "--boundary",
            "-1:2",
            "--colors",
            "RasMol",
            "--show",
            "bonds",
            "--show",
            "boundary",
            "--benchmark",
            "5",
            "--window-shot",
            "w.png",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.boundary, Some((-1.0, 2.0)));
        assert_eq!(args.colors, ColorScheme::Rasmol);
        assert_eq!(args.show, ["bonds", "boundary"]);
        assert_eq!(args.window_shot, Some(PathBuf::from("w.png")));
        assert!(run(&["--boundary", "2:1"]).is_err());
        assert!(run(&["--boundary", "0:101"]).is_err());
        assert!(run(&["--boundary", "1"]).is_err());
        assert!(run(&["--colors", "pastel"]).is_err());
        assert!(run(&["--show", "settings"]).is_err());
        assert!(run(&["--window-shot", "w.png"]).is_err(), "needs --benchmark");
    }

    #[test]
    fn a_file_argument_opens_it() {
        let Command::Run(args) = run(&["--no-vsync", "dir/SrTiO3.cif.gz"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.open, Some(PathBuf::from("dir/SrTiO3.cif.gz")));
        assert!(!args.vsync);
    }

    #[test]
    fn sizes_parse_and_validate() {
        assert_eq!(parse_size("2560x1440").unwrap(), (2560, 1440));
        assert_eq!(parse_size("800X600").unwrap(), (800, 600));
        assert!(parse_size("0x10").is_err());
        assert!(parse_size("1920").is_err());
    }

    #[test]
    fn supercells_take_one_or_three_counts() {
        assert_eq!(parse_cells("12").unwrap(), [12; 3]);
        assert_eq!(parse_cells("2x4x3").unwrap(), [2, 4, 3]);
        assert_eq!(parse_cells("2X4X3").unwrap(), [2, 4, 3]);
        assert_eq!(parse_cells("2×4×3").unwrap(), [2, 4, 3]);
        assert!(parse_cells("2x4").is_err());
        assert!(parse_cells("2x0x3").is_err());
        assert!(parse_cells("2x4x121").is_err());
        assert!(parse_cells("ax4x3").is_err());
    }

    #[test]
    fn the_window_starts_empty_unless_the_demo_is_asked_for() {
        let demo = |words: &[&str]| match run(words).unwrap() {
            Command::Run(args) => args.demo,
            Command::Help => panic!(),
        };
        assert!(!demo(&[]));
        assert!(demo(&["--demo"]));
        assert!(demo(&["--supercell", "4"]));
        assert!(!demo(&["a.cif", "--supercell", "2"]));
        assert!(!demo(&["--new", "crystal", "--supercell", "2"]));
        assert!(run(&["a.cif", "--demo"]).is_err());
        assert!(run(&["--new", "molecule", "--demo"]).is_err());
    }

    #[test]
    fn bad_input_is_rejected() {
        assert!(run(&["--supercell", "0"]).is_err());
        assert!(run(&["--supercell"]).is_err());
        assert!(run(&["--frobnicate"]).is_err());
        let Command::Run(args) = run(&["a.cif", "b.cif", "c.xyz"]).unwrap() else { panic!() };
        assert_eq!(args.open, Some(PathBuf::from("a.cif")));
        assert_eq!(args.more, [PathBuf::from("b.cif"), PathBuf::from("c.xyz")]);
        let Command::Run(args) = run(&[
            "a.cif",
            "--phase",
            "b.cif@0.5,0,0.25:space",
            "--phase",
            "c@home.cif",
            "--phase",
            "C:\\x\\d.cif:wire",
        ])
        .unwrap() else {
            panic!("a run")
        };
        let phase =
            |path: &str, origin, style| PhaseArg { path: PathBuf::from(path), origin, style };
        assert_eq!(
            args.phases,
            [
                phase("b.cif", [0.5, 0.0, 0.25], Some(AtomStyle::SpaceFilling)),
                phase("c@home.cif", [0.0; 3], None),
                phase("C:\\x\\d.cif", [0.0; 3], Some(AtomStyle::Wireframe)),
            ]
        );
        assert!(run(&["a.cif", "--phase", "b.cif@0.5,x,0"]).is_err());
        assert!(run(&["--screenshot", "x.png"]).is_err());
        assert_eq!(run(&["--help"]).unwrap(), Command::Help);
    }
}
