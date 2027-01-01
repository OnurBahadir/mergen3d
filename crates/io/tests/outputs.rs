//! What is read from the output files of DFT and quantum-chemistry
//! programs. The samples are written here in the form of each program's
//! output, shortened, with made-up numbers.

use glam::DVec3;
use mergen3d_core::ColumnData;
use mergen3d_io::calculation::{
    BOHR, Calculation, EV_A3_TO_GPA, Ending, HARTREE, OutputKind, RYDBERG, Task,
};
use mergen3d_io::{Phonons, ReadOptions, TrajectoryFormat, columns};

const OUTCAR: &str = " vasp.6.3.0 20Jan22 (build Jan 01 2027 10:00:00) complex

 INCAR:
 POTCAR:    PAW_PBE Mg 13Apr2007
 POTCAR:    PAW_PBE O 08Apr2002
   VRHFIN =Mg: 3s3p
   TITEL  = PAW_PBE Mg 13Apr2007
   POMASS =   24.305; ZVAL   =    2.000    mass and valenz
   VRHFIN =O: s2p4
   TITEL  = PAW_PBE O 08Apr2002
   POMASS =   16.000; ZVAL   =    6.000    mass and valenz
 generate k-points for:    4    4    4
   k-points           NKPTS =     10   k-points in BZ     NKDIM =     10   number of bands    NBANDS=      8
   number of dos      NEDOS =    301   number of ions     NIONS =      2
   ions per type =               1   1
   ENCUT  =  520.0 eV  38.22 Ry    6.18 a.u.
   ISPIN  =      2    spin polarized calculation?
   NELM   =     60;   NELMIN=  2; NELMDL= -5     # of ELM steps
   EDIFF  = 0.1E-05   stopping-criterion for ELM
   EDIFFG = -.1E-01   stopping-criterion for IOM
   NSW    =     20    number of steps for IOM
   IBRION =      2    ionic relax: 0-MD 1-quasi-New 2-CG
   ISIF   =      3    stress and relaxation
   NELECT =       8.0000    total number of electrons
   ISMEAR =     0;   SIGMA  =   0.05  broadening in eV -4-tet -1-fermi 0-gaus

      direct lattice vectors                 reciprocal lattice vectors
     0.000000000  2.100000000  2.100000000    -0.238095238  0.238095238  0.238095238
     2.100000000  0.000000000  2.100000000     0.238095238 -0.238095238  0.238095238
     2.100000000  2.100000000  0.000000000     0.238095238  0.238095238 -0.238095238

--------------------------------------- Iteration      1(   1)  ---------------------------------------
--------------------------------------- Iteration      1(   9)  ---------------------------------------
 number of electron       8.0000000 magnetization       1.5000000
------------------------ aborting loop because EDIFF is reached ----------------------------------------

 magnetization (x)

# of ion       s       p       d       tot
------------------------------------------
    1        0.100   0.150   0.000   0.250
    2        0.050   1.200   0.000   1.250
--------------------------------------------------
tot          0.150   1.350   0.000   1.500

  FORCE on cell =-STRESS in cart. coord.  units (eV):
  Total       1.00000     2.00000     3.00000     0.10000     0.20000     0.30000
  in kB      10.00000    20.00000    30.00000     1.00000     2.00000     3.00000
  external pressure =       20.00 kB  Pullay stress =        0.00 kB

      direct lattice vectors                 reciprocal lattice vectors
     0.000000000  2.100000000  2.100000000    -0.238095238  0.238095238  0.238095238
     2.100000000  0.000000000  2.100000000     0.238095238 -0.238095238  0.238095238
     2.100000000  2.100000000  0.000000000     0.238095238  0.238095238 -0.238095238

 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.00000      0.00000      0.00000         0.030000     -0.040000      0.000000
      2.15000      2.10000      2.10000        -0.030000      0.040000      0.000000
 -----------------------------------------------------------------------------------
    total drift:                                0.000000      0.000000      0.000000

  FREE ENERGIE OF THE ION-ELECTRON SYSTEM (eV)
  ---------------------------------------------------
  free  energy   TOTEN  =       -11.90000000 eV

  energy  without entropy=      -11.88000000  energy(sigma->0) =      -11.89000000

--------------------------------------- Iteration      2(   1)  ---------------------------------------
--------------------------------------- Iteration      2(   5)  ---------------------------------------
 number of electron       8.0000000 magnetization       1.4000000
------------------------ aborting loop because EDIFF is reached ----------------------------------------
  in kB      -1.00000    -2.00000    -3.00000     0.00000     0.00000     0.00000

      direct lattice vectors                 reciprocal lattice vectors
     0.000000000  2.110000000  2.110000000    -0.236966825  0.236966825  0.236966825
     2.110000000  0.000000000  2.110000000     0.236966825 -0.236966825  0.236966825
     2.110000000  2.110000000  0.000000000     0.236966825  0.236966825 -0.236966825

 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.00000      0.00000      0.00000         0.003000     -0.004000      0.000000
      2.11000      2.11000      2.11000        -0.003000      0.004000      0.000000
 -----------------------------------------------------------------------------------

  free  energy   TOTEN  =       -12.00000000 eV

  energy  without entropy=      -11.98000000  energy(sigma->0) =      -11.99000000

 reached required accuracy - stopping structural energy minimisation

 General timing and accounting informations for this job:
";

/// The end of a run with IBRION 5: two atoms, one unstable mode.
const OUTCAR_MODES: &str = "
 Eigenvectors and eigenvalues of the dynamical matrix
 ----------------------------------------------------


   1 f  =   12.000000 THz    75.398224 2PiTHz  400.276910 cm-1    49.628007 meV
             X         Y         Z           dx          dy          dz
      0.000000  0.000000  0.000000            0    0.600000           0
      2.100000  2.100000  2.100000            0   -0.800000           0

   2 f/i=    1.500000 THz     9.424778 2PiTHz   50.034614 cm-1     6.203501 meV
             X         Y         Z           dx          dy          dz
      0.000000  0.000000  0.000000     0.800000           0           0
      2.100000  2.100000  2.100000     0.600000           0           0

 Eigenvectors after division by SQRT(mass)
";

const VASPRUN: &str = r#"<?xml version="1.0" encoding="ISO-8859-1"?>
<modeling>
 <generator>
  <i name="program" type="string">vasp </i>
  <i name="version" type="string">5.4.4  </i>
 </generator>
 <incar>
  <i type="string" name="PREC">accurate</i>
  <i type="int" name="IBRION">     0</i>
 </incar>
 <kpoints>
  <generation param="Gamma">
   <v type="int" name="divisions">       2        2        1 </v>
  </generation>
  <varray name="kpointlist" >
   <v>       0.00000000       0.00000000       0.00000000 </v>
   <v>       0.50000000       0.00000000       0.00000000 </v>
  </varray>
 </kpoints>
 <parameters>
  <separator name="electronic" >
   <i name="ENMAX">    400.00000000</i>
   <i name="EDIFF">      0.00010000</i>
   <i type="int" name="NELM">     4</i>
   <i name="NELECT">      2.00000000</i>
  </separator>
  <separator name="ionic" >
   <i type="int" name="NSW">     5</i>
   <i type="int" name="IBRION">     0</i>
   <i name="POTIM">      0.50000000</i>
   <i name="TEBEG">    300.00000000</i>
  </separator>
  <i type="string" name="GGA">PS</i>
  <separator name="response functions" >
   <i type="int" name="NELM">     1</i>
  </separator>
 </parameters>
 <atominfo>
  <array name="atoms" >
   <set>
    <rc><c>H </c><c>   1</c></rc>
    <rc><c>H </c><c>   1</c></rc>
   </set>
  </array>
  <array name="atomtypes" >
   <set>
    <rc><c>   2</c><c>H </c><c>      1.00000000</c><c>      1.00000000</c><c>  PAW_PBE H 15Jun2001                  </c></rc>
   </set>
  </array>
 </atominfo>
 <structure name="initialpos" >
  <crystal>
   <varray name="basis" >
    <v>       4.00000000       0.00000000       0.00000000 </v>
    <v>       0.00000000       4.00000000       0.00000000 </v>
    <v>       0.00000000       0.00000000       5.00000000 </v>
   </varray>
  </crystal>
  <varray name="positions" >
   <v>       0.00000000       0.00000000       0.00000000 </v>
   <v>       0.00000000       0.00000000       0.15000000 </v>
  </varray>
 </structure>
 <calculation>
  <scstep>
   <energy>
    <i name="e_fr_energy">     -6.50000000 </i>
    <i name="e_0_energy">     -6.49000000 </i>
   </energy>
  </scstep>
  <scstep>
   <energy>
    <i name="e_fr_energy">     -6.70000000 </i>
    <i name="e_wo_entrp">     -6.68000000 </i>
    <i name="e_0_energy">     -6.69000000 </i>
   </energy>
  </scstep>
  <structure>
   <crystal>
    <varray name="basis" >
     <v>       4.00000000       0.00000000       0.00000000 </v>
     <v>       0.00000000       4.00000000       0.00000000 </v>
     <v>       0.00000000       0.00000000       5.00000000 </v>
    </varray>
   </crystal>
   <varray name="positions" >
    <v>       0.00000000       0.00000000       0.00000000 </v>
    <v>       0.00000000       0.00000000       0.15000000 </v>
   </varray>
  </structure>
  <varray name="forces" >
   <v>       0.00000000       0.00000000      -0.50000000 </v>
   <v>       0.00000000       0.00000000       0.50000000 </v>
  </varray>
  <varray name="stress" >
   <v>      10.00000000       0.00000000       0.00000000 </v>
   <v>       0.00000000      20.00000000       0.00000000 </v>
   <v>       0.00000000       0.00000000      30.00000000 </v>
  </varray>
  <energy>
   <i name="e_fr_energy">     -6.70000000 </i>
   <i name="e_wo_entrp">     -6.68000000 </i>
   <i name="e_0_energy">      0.00000000 </i>
   <i name="kinetic">      0.03877500 </i>
  </energy>
 </calculation>
 <calculation>
  <scstep>
   <energy>
    <i name="e_fr_energy">     -6.71000000 </i>
    <i name="e_0_energy">     -6.71000000 </i>
   </energy>
  </scstep>
  <structure>
   <crystal>
    <varray name="basis" >
     <v>       4.00000000       0.00000000       0.00000000 </v>
     <v>       0.00000000       4.00000000       0.00000000 </v>
     <v>       0.00000000       0.00000000       5.00000000 </v>
    </varray>
   </crystal>
   <varray name="positions" >
    <v>       0.00000000       0.00000000       0.99000000 </v>
    <v>       0.00000000       0.00000000       0.16000000 </v>
   </varray>
  </structure>
  <varray name="forces" >
   <v>       0.00000000       0.000"#;

const ESPRESSO: &str = "
     Program PWSCF v.7.2 starts on  1Jan2027 at 10: 0: 0

     bravais-lattice index     =            0
     lattice parameter (alat)  =      10.0000  a.u.
     number of atoms/cell      =            2
     number of electrons       =        16.00
     number of Kohn-Sham states=           14
     kinetic-energy cutoff     =      40.0000  Ry
     charge density cutoff     =     320.0000  Ry
     scf convergence threshold =      1.0E-08
     Exchange-correlation= PBE
     nstep                     =           50
     celldm(1)=  10.000000  celldm(2)=   0.000000  celldm(3)=   0.000000

     crystal axes: (cart. coord. in units of alat)
               a(1) = (   1.000000   0.000000   0.000000 )
               a(2) = (   0.000000   1.000000   0.000000 )
               a(3) = (   0.000000   0.000000   0.500000 )

     PseudoPot. # 1 for Fe read from file:
     ./pseudo/Fe.pbe-spn.UPF

     Starting magnetic structure

   Cartesian axes

     site n.     atom                  positions (alat units)
         1           Fe1 tau(   1) = (   0.0000000   0.0000000   0.0000000  )
         2           Fe2 tau(   2) = (   0.5000000   0.5000000   0.2500000  )

     number of k points=     4  Marzari-Vanderbilt smearing, width (Ry)=  0.0200

     Self-consistent Calculation

     Magnetic moment per site  (integrated on atomic sphere of radius R)
     atom   1 (R=0.357)  charge= 13.0000  magn=  2.2500
     atom   2 (R=0.357)  charge= 13.0000  magn= -1.2500

!    total energy              =    -200.00000000 Ry
     total magnetization       =     1.00 Bohr mag/cell
     absolute magnetization    =     3.50 Bohr mag/cell
     convergence has been achieved in  11 iterations

     Forces acting on atoms (cartesian axes, Ry/au):

     atom    1 type  1   force =     0.10000000    0.00000000    0.00000000
     atom    2 type  2   force =    -0.10000000    0.00000000    0.00000000

     Total force =     0.141421     Total SCF correction =     0.000010

     Computing stress (Cartesian axis) and pressure

          total   stress  (Ry/bohr**3)                   (kbar)     P=       14.71
   0.00010000   0.00001000   0.00002000           14.71        1.47        2.94
   0.00001000   0.00010000   0.00003000            1.47       14.71        4.41
   0.00002000   0.00003000   0.00010000            2.94        4.41       14.71

     BFGS Geometry Optimization

CELL_PARAMETERS (alat= 10.00000000)
   1.010000000   0.000000000   0.000000000
   0.000000000   1.010000000   0.000000000
   0.000000000   0.000000000   0.505000000

ATOMIC_POSITIONS (crystal)
Fe1              0.0000000000        0.0000000000        0.0000000000    0   0   0
Fe2              0.5000000000        0.5000000000        0.4800000000

     Self-consistent Calculation

!    total energy              =    -200.01000000 Ry
     total magnetization       =     0.90 Bohr mag/cell
     convergence NOT achieved after 100 iterations: stopping

     Forces acting on atoms (cartesian axes, Ry/au):

     atom    1 type  1   force =     0.00000000    0.00100000    0.00000000
     atom    2 type  2   force =     0.00000000   -0.00100000    0.00000000

     bfgs converged in   2 scf cycles and   1 bfgs steps
     JOB DONE.
";

const CASTEP: &str = " | CCC   AA    SSS  TTTTT  EEEEE  PPPP        |
 | Welcome to Academic Release CASTEP version 23.1           |

 type of calculation                            : geometry optimization
 using functional                               : PBE for solids (2008)
 plane wave basis set cut-off                   :   500.0000   eV
 treating system as spin-polarized
 number of  electrons                           :  12.00
 number of bands                                :          9
 total energy / atom convergence tol.           : 0.1000E-04   eV
 max ionic |force| tolerance                    : 0.5000E-01   eV/A
 smearing scheme                                : Gaussian
 smearing width                                 : 0.2000       eV

                            -------------------------------
                                      Unit Cell
                            -------------------------------
        Real Lattice(A)              Reciprocal Lattice(1/A)
   4.0000000     0.0000000     0.0000000        1.570796327   0.000000000   0.000000000
   0.0000000     4.0000000     0.0000000        0.000000000   1.570796327   0.000000000
   0.0000000     0.0000000     6.0000000        0.000000000   0.000000000   1.047197551

            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            x  Element         Atom        Fractional coordinates of atoms  x
            x                 Number           u          v          w      x
            x----------------------------------------------------------x
            x  Na:1              1         0.000000   0.000000   0.000000   x
            x  Cl                1         0.500000   0.500000   0.400000   x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx

    MP grid size for SCF calculation is  4  4  3
    Number of kpoints used =    12

------------------------------------------------------------------------ <-- SCF
SCF loop      Energy           Fermi           Energy gain       Timer   <-- SCF
------------------------------------------------------------------------ <-- SCF
Initial  -1.00000000E+002  0.00000000E+000                         1.00  <-- SCF
      1  -1.20000000E+003  1.00000000E+000   1.00000000E+002       2.00  <-- SCF
      2  -1.25000000E+003  1.10000000E+000   1.00000000E+001       3.00  <-- SCF
------------------------------------------------------------------------ <-- SCF
Integrated Spin Density     =    0.500000     hbar/2

Final energy, E             =  -1250.000000000     eV
Final free energy (E-TS)    =  -1250.020000000     eV
(energies not corrected for finite basis set)
NB est. 0K energy (E-0.5TS)      =  -1250.010000000     eV

 ******************************** Constrained Forces ********************************
 *                                                                                  *
 *                        Cartesian components (eV/A)                               *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * Na:1            1      0.00000(cons'd)      0.00000(cons'd)     -0.20000         *
 * Cl              1      0.00000              0.00000              0.20000         *
 *                                                                                  *
 ************************************************************************************

 ***************** Stress Tensor *****************
 *                                               *
 *          Cartesian components (GPa)           *
 * --------------------------------------------- *
 *             x             y             z     *
 *                                               *
 *  x     -1.000000      0.100000      0.200000  *
 *  y      0.100000     -2.000000      0.300000  *
 *  z      0.200000      0.300000     -3.000000  *
 *                                               *
 *  Pressure:    2.0000                          *
 *************************************************

        Real Lattice(A)              Reciprocal Lattice(1/A)
   4.0000000     0.0000000     0.0000000        1.570796327   0.000000000   0.000000000
   0.0000000     4.0000000     0.0000000        0.000000000   1.570796327   0.000000000
   0.0000000     0.0000000     6.1000000        0.000000000   0.000000000   1.030030378

            x  Element         Atom        Fractional coordinates of atoms  x
            x                 Number           u          v          w      x
            x----------------------------------------------------------x
            x  Na:1              1         0.000000   0.000000   0.000000   x
            x  Cl                1         0.500000   0.500000   0.410000   x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx

Final energy, E             =  -1250.100000000     eV
Final free energy (E-TS)    =  -1250.120000000     eV
NB est. 0K energy (E-0.5TS)      =  -1250.110000000     eV

 LBFGS: Geometry optimization completed successfully.

 Total time          =     10.00 s
";

const AIMS: &str = "------------------------------------------------------------
          Invoking FHI-aims ...

          FHI-aims version      : 231212
------------------------------------------------------------

  xc               pbe
  relativistic     atomic_zora scalar
  relax_geometry   bfgs 1e-2
  k_grid           3 3 3
  occupation_type  gaussian 0.01

  Input geometry:
  | Unit cell:
  |        5.00000000        0.00000000        0.00000000
  |        0.00000000        5.00000000        0.00000000
  |        0.00000000        0.00000000        5.00000000
  | Atomic structure:
  |       Atom                x [A]            y [A]            z [A]
  |    1: Species Si            0.00000000        0.00000000        0.00000000
  |    2: Species C             1.20000000        1.25000000        1.25000000

  Begin self-consistency iteration #    1
  Begin self-consistency iteration #    7
  Self-consistency cycle converged.

  | Total energy uncorrected      :         -0.887000000000000E+04 eV
  | Total energy corrected        :         -0.887010000000000E+04 eV  <-- do not rely on this value for anything but (periodic) metals
  | Electronic free energy        :         -0.887020000000000E+04 eV

  Total atomic forces (unitary forces cleaned) [eV/Ang]:
  |    1          0.100000000000000E+00          0.000000000000000E+00          0.000000000000000E+00
  |    2         -0.100000000000000E+00          0.000000000000000E+00          0.000000000000000E+00

  Present geometry is not yet converged.

  Updated atomic structure:
                         x [A]             y [A]             z [A]
  lattice_vector         5.00000000        0.00000000        0.00000000
  lattice_vector         0.00000000        5.00000000        0.00000000
  lattice_vector         0.00000000        0.00000000        5.10000000

            atom         0.00000000        0.00000000        0.00000000  Si
            atom         1.25000000        1.25000000        1.27000000  C

  Begin self-consistency iteration #    1
  Begin self-consistency iteration #    4
  Self-consistency cycle converged.

  | Total energy uncorrected      :         -0.887100000000000E+04 eV
  | Total energy corrected        :         -0.887110000000000E+04 eV  <-- do not rely on this value for anything but (periodic) metals
  | Electronic free energy        :         -0.887120000000000E+04 eV

  Total atomic forces (unitary forces cleaned) [eV/Ang]:
  |    1          0.000000000000000E+00          0.300000000000000E-02          0.000000000000000E+00
  |    2          0.000000000000000E+00         -0.300000000000000E-02          0.000000000000000E+00

  Present geometry is converged.

          Have a nice day.
";

/// Water, turned between the two orientations by a quarter about x:
/// y → z, z → −y. Three modes.
const GAUSSIAN: &str = " Entering Gaussian System, Link 0=g16
 ******************************************
 Gaussian 16:  ES64L-G16RevC.01  3-Jul-2019
 ******************************************
 ----------------------
 #p B3LYP/6-31G(d) freq
 ----------------------
 Charge =  0 Multiplicity = 1
 AtmWgt=  15.9949146   1.0078250   1.0078250
                          Input orientation:
 ---------------------------------------------------------------------
 Center     Atomic      Atomic             Coordinates (Angstroms)
 Number     Number       Type             X           Y           Z
 ---------------------------------------------------------------------
      1          8           0        0.000000    0.120000    0.000000
      2          1           0        0.760000   -0.480000    0.000000
      3          1           0       -0.760000   -0.480000    0.000000
 ---------------------------------------------------------------------
                         Standard orientation:
 ---------------------------------------------------------------------
 Center     Atomic      Atomic             Coordinates (Angstroms)
 Number     Number       Type             X           Y           Z
 ---------------------------------------------------------------------
      1          8           0        0.000000    0.000000    0.120000
      2          1           0        0.760000    0.000000   -0.480000
      3          1           0       -0.760000    0.000000   -0.480000
 ---------------------------------------------------------------------
 Standard basis: 6-31G(d) (6D, 7F)
     5 alpha electrons        5 beta electrons
 SCF Done:  E(RB3LYP) =  -76.4000000000     A.U. after   10 cycles
 Harmonic frequencies (cm**-1), IR intensities (KM/Mole), Raman scattering
 activities (A**4/AMU), depolarization ratios for plane and unpolarized
 incident light, reduced masses (AMU), force constants (mDyne/A),
 and normal coordinates:
                      1                      2                      3
                     A1                     A1                     B2
 Frequencies --   1700.0000              3700.0000              3800.0000
 Red. masses --      1.0800                 1.0400                 1.0800
 Frc consts  --      1.8000                 8.4000                 9.2000
 IR Inten    --     70.0000                 2.0000                20.0000
  Atom  AN      X      Y      Z        X      Y      Z        X      Y      Z
     1   8     0.00   0.00   0.07     0.00   0.00   0.05     0.07   0.00   0.00
     2   1    -0.43   0.00  -0.56     0.58   0.00  -0.40    -0.56   0.00   0.43
     3   1     0.43   0.00  -0.56    -0.58   0.00  -0.40    -0.56   0.00  -0.43

 -------------------------------------------------------------------
 Center     Atomic                   Forces (Hartrees/Bohr)
 Number     Number              X              Y              Z
 -------------------------------------------------------------------
      1        8           0.000000000    0.002000000    0.000000000
      2        1           0.000000000   -0.001000000    0.000000000
      3        1           0.000000000   -0.001000000    0.000000000
 -------------------------------------------------------------------
 Normal termination of Gaussian 16 at Fri Jan  1 10:00:00 2027.
";

const ORCA: &str = "
                                 *****************
                                 * O   R   C   A *
                                 *****************

                         Program Version 6.0.1  -   RELEASE  -

|  1> ! B3LYP def2-SVP D4 Opt Freq # both
Your calculation utilizes the basis: def2-SVP

                         *****************************************
                         *    GEOMETRY OPTIMIZATION CYCLE   1    *
                         *****************************************
---------------------------------
CARTESIAN COORDINATES (ANGSTROEM)
---------------------------------
  H      0.000000    0.000000    0.000000
  H      0.000000    0.000000    0.800000

 Total Charge           Charge          ....    0
 Multiplicity           Mult            ....    1
 Number of Electrons    NEL             ....    2
               *           SCF CONVERGED AFTER   6 CYCLES          *
FINAL SINGLE POINT ENERGY        -1.160000000000

------------------
CARTESIAN GRADIENT
------------------

   1   H   :    0.000000000    0.000000000   -0.030000000
   2   H   :    0.000000000    0.000000000    0.030000000

                    ***********************HURRAY********************
                    ***        THE OPTIMIZATION HAS CONVERGED     ***
---------------------------------
CARTESIAN COORDINATES (ANGSTROEM)
---------------------------------
  H      0.000000    0.000000    0.025000
  H      0.000000    0.000000    0.775000

CARTESIAN COORDINATES (A.U.)
  NO LB      ZA    FRAG     MASS         X           Y           Z
   0 H     1.0000    0     1.008    0.000000    0.000000    0.047243
   1 H     1.0000    0     1.008    0.000000    0.000000    1.464538

               *           SCF CONVERGED AFTER   4 CYCLES          *
FINAL SINGLE POINT ENERGY        -1.170000000000

-----------------------
VIBRATIONAL FREQUENCIES
-----------------------

Scaling factor for frequencies =  1.000000000  (already applied!)

     0:       0.00 cm**-1
     1:       0.00 cm**-1
     2:       0.00 cm**-1
     3:       0.00 cm**-1
     4:       0.00 cm**-1
     5:    4400.00 cm**-1

------------
NORMAL MODES
------------

                  0          1          2          3          4          5
      0       0.000000   0.000000   0.000000   0.000000   0.000000   0.000000
      1       0.000000   0.000000   0.000000   0.000000   0.000000   0.000000
      2       0.000000   0.000000   0.000000   0.000000   0.000000   0.707107
      3       0.000000   0.000000   0.000000   0.000000   0.000000   0.000000
      4       0.000000   0.000000   0.000000   0.000000   0.000000   0.000000
      5       0.000000   0.000000   0.000000   0.000000   0.000000  -0.707107

                             ****ORCA TERMINATED NORMALLY****
";

const ALL: [(&str, OutputKind); 7] = [
    (OUTCAR, OutputKind::Outcar),
    (VASPRUN, OutputKind::Vasprun),
    (ESPRESSO, OutputKind::Espresso),
    (CASTEP, OutputKind::Castep),
    (AIMS, OutputKind::Aims),
    (GAUSSIAN, OutputKind::Gaussian),
    (ORCA, OutputKind::Orca),
];

fn read(text: &str) -> Calculation {
    Calculation::read_str(text).unwrap()
}

#[track_caller]
fn near(a: Option<f64>, b: f64) {
    let a = a.expect("a value");
    assert!((a - b).abs() < 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

#[track_caller]
fn at(a: DVec3, x: f64, y: f64, z: f64) {
    assert!(a.abs_diff_eq(DVec3::new(x, y, z), 1e-9), "{a} is not {x} {y} {z}");
}

#[track_caller]
fn stress(made: &Calculation, step: usize, wanted: [f64; 6]) {
    let found = made.steps[step].stress.unwrap();
    for (a, b) in found.iter().zip(wanted) {
        assert!((a - b).abs() < 1e-9, "{found:?} is not {wanted:?}");
    }
}

#[test]
fn files_are_told_apart_by_their_contents() {
    for (text, kind) in ALL {
        assert_eq!(OutputKind::sniff(text), Some(kind));
        assert_eq!(read(text).kind, kind);
    }
    assert_eq!(OutputKind::sniff("Si\n1.0\n5 0 0\n0 5 0\n0 0 5\n"), None);
    assert!(Calculation::read_str("").is_err());
}

#[test]
fn an_outcar_of_a_relaxation() {
    let made = read(OUTCAR);
    assert_eq!(made.version.as_deref(), Some("6.3.0"));
    assert_eq!((made.task, &made.ending), (Task::Relaxation, &Ending::Finished));
    assert_eq!(made.outcome(), "relaxed to its criterion");
    assert!(made.is_sound());
    assert_eq!(made.setting("Functional"), Some("PBE"));
    assert_eq!(made.setting("Cutoff"), Some("520 eV"));
    assert_eq!(made.setting("k-points"), Some("4 × 4 × 4 (10 points)"));
    assert_eq!(made.setting("Spin"), Some("polarized"));
    assert_eq!(made.setting("Relaxed"), Some("atoms and cell"));
    assert_eq!(made.setting("Relaxation criterion"), Some("forces < 0.01 eV/Å"));
    let symbols: Vec<&str> = made.atoms.atoms.elements().iter().map(|e| e.symbol()).collect();
    assert_eq!(symbols, ["Mg", "O"]);

    assert_eq!(made.steps.len(), 2);
    let step = &made.steps[0];
    near(step.energy, -11.89);
    near(step.free_energy, -11.90);
    at(step.positions[1], 2.15, 2.1, 2.1);
    at(step.forces.as_ref().unwrap()[0], 0.03, -0.04, 0.0);
    near(made.largest_force(0).map(|f| f.0), 0.05);
    // xx, yy, zz, yz, xz, xy from xx, yy, zz, xy, yz, zx in kB.
    stress(&made, 0, [-1.0, -2.0, -3.0, -0.2, -0.3, -0.1]);
    near(step.pressure(), 2.0);
    near(step.moment(), 1.5);
    at(step.moments.as_ref().unwrap()[1], 0.0, 0.0, 1.25);
    assert_eq!((step.scf, step.scf_converged), (Some(9), Some(true)));
    let step = &made.steps[1];
    near(step.energy, -11.99);
    near(step.lattice.map(|l| l.volume()), 2.0 * 2.11f64.powi(3));
    assert_eq!(step.scf, Some(5));

    // The structure of a step has its forces and moments with it.
    let structure = made.structure(0);
    let names: Vec<&str> = structure.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, [columns::FORCES, columns::MAGNETIC_MOMENT]);
}

#[test]
fn an_outcar_still_being_written() {
    let at = OUTCAR.find("Iteration      2(   5)").unwrap();
    let made = read(&OUTCAR[..at]);
    assert_eq!((made.steps.len(), &made.ending), (1, &Ending::CutShort));
    assert!(!made.is_sound());
    // Before the first step is done, the atoms it started from.
    let at = OUTCAR.find("--------------------------------------- Iteration      1").unwrap();
    let start = format!(
        "{} position of ions in cartesian coordinates  (Angst):\n   0.0  0.0  0.0\n   2.1  2.1  2.1\n",
        &OUTCAR[..at]
    );
    let made = read(&start);
    assert_eq!((made.steps.len(), made.steps[0].energy), (1, None));
    assert_eq!(made.warnings.len(), 1);
}

#[test]
fn modes_of_an_outcar() {
    let text = OUTCAR.replace("IBRION =      2", "IBRION =      5") + OUTCAR_MODES;
    let made = read(&text);
    assert_eq!((made.task, made.opening_step()), (Task::Frequencies, 0));
    let modes = made.modes.as_ref().unwrap();
    // Ascending, unstable ones first.
    assert_eq!(modes.frequencies, [-1.5, 12.0]);
    at(modes.vectors[1][1], 0.0, -0.8, 0.0);
    assert_eq!(modes.masses, [24.305, 16.0]);
    let phonons = Phonons::of_calculation(&made).unwrap();
    assert!(!phonons.is_molecule() && phonons.has_eigenvectors);
    assert_eq!(phonons.band_count(), 2);
}

#[test]
fn a_vasprun_cut_off_in_its_second_step() {
    let made = read(VASPRUN);
    assert_eq!(made.version.as_deref(), Some("5.4.4"));
    assert_eq!((made.task, &made.ending), (Task::Dynamics, &Ending::CutShort));
    assert_eq!(made.setting("Functional"), Some("PBEsol"));
    assert_eq!(made.setting("k-points"), Some("2 × 2 × 1, Γ-centered (2 points)"));
    assert_eq!(made.time_step_fs, Some(0.5));
    assert_eq!(made.steps.len(), 2);
    let step = &made.steps[0];
    // The step's own energy without smearing is 0 in some versions.
    near(step.energy, -6.69);
    near(step.free_energy, -6.70);
    near(step.pressure(), 2.0);
    at(step.positions[1], 0.0, 0.0, 0.75);
    // 2 · 0.038775 eV over three degrees of freedom.
    let t = step.temperature.unwrap();
    assert!((t - 299.98).abs() < 0.02, "{t}");
    assert_eq!((step.scf, step.scf_converged), (Some(2), Some(true)));
    // The forces of the last one are cut off.
    assert_eq!(made.steps[1].forces, None);
    at(made.steps[1].positions[0], 0.0, 0.0, 4.95);
}

#[test]
fn an_espresso_cell_relaxation() {
    let made = read(ESPRESSO);
    assert_eq!(made.program_text(), "Quantum ESPRESSO 7.2");
    assert_eq!(made.task, Task::Relaxation);
    assert_eq!(made.setting("Functional"), Some("PBE"));
    assert_eq!(made.setting("Cutoff"), Some("40 Ry (544 eV)"));
    assert_eq!(made.setting("Smearing"), Some("Marzari–Vanderbilt, 0.02 Ry"));
    assert_eq!(made.setting("Pseudopotentials"), Some("Fe.pbe-spn.UPF"));
    let labels: Vec<&str> = made.atoms.sites.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["Fe1", "Fe2"]);
    let fixed = made.atoms.column(columns::SELECTIVE_DYNAMICS).unwrap();
    let ColumnData::Logical { values, .. } = &fixed.data else { panic!("{fixed:?}") };
    assert_eq!(values[..], [false, false, false, true, true, true]);

    assert_eq!(made.steps.len(), 2);
    let step = &made.steps[0];
    near(step.energy, -200.0 * RYDBERG);
    let a = 10.0 * BOHR;
    at(step.positions[1], 0.5 * a, 0.5 * a, 0.25 * a);
    near(step.forces.as_ref().map(|f| f[0].x), 0.1 * RYDBERG / BOHR);
    let unit = RYDBERG / BOHR.powi(3) * EV_A3_TO_GPA;
    stress(&made, 0, [1e-4, 1e-4, 1e-4, 3e-5, 2e-5, 1e-5].map(|s| -s * unit));
    near(step.moment(), 1.0);
    at(step.moments.as_ref().unwrap()[1], 0.0, 0.0, -1.25);
    assert_eq!((step.scf, step.scf_converged), (Some(11), Some(true)));
    let step = &made.steps[1];
    at(step.positions[1], 0.505 * a, 0.505 * a, 0.48 * 0.505 * a);
    assert_eq!((step.scf, step.scf_converged), (Some(100), Some(false)));
    near(step.moment(), 0.9);
}

#[test]
fn a_castep_relaxation() {
    let made = read(CASTEP);
    assert_eq!(made.version.as_deref(), Some("23.1"));
    assert_eq!(made.outcome(), "relaxed to its criterion");
    assert_eq!(made.setting("Functional"), Some("PBEsol"));
    assert_eq!(made.setting("k-points"), Some("4 × 4 × 3 (12 points)"));
    assert_eq!(made.setting("Relaxation criterion"), Some("forces < 0.05 eV/Å"));
    assert_eq!(made.atoms.sites[0].label, "Na:1");
    assert_eq!(made.steps.len(), 2);
    let step = &made.steps[0];
    near(step.energy, -1250.01);
    near(step.free_energy, -1250.02);
    at(step.positions[1], 2.0, 2.0, 2.4);
    at(step.forces.as_ref().unwrap()[0], 0.0, 0.0, -0.2);
    stress(&made, 0, [-1.0, -2.0, -3.0, 0.3, 0.2, 0.1]);
    near(step.pressure(), 2.0);
    near(step.moment(), 0.5);
    assert_eq!(step.scf, Some(2));
    at(made.steps[1].positions[1], 2.0, 2.0, 0.41 * 6.1);
    let fixed = made.atoms.column(columns::SELECTIVE_DYNAMICS).unwrap();
    let ColumnData::Logical { values, .. } = &fixed.data else { panic!("{fixed:?}") };
    assert_eq!(values[..], [false, false, true, true, true, true]);
}

#[test]
fn an_aims_relaxation() {
    let made = read(AIMS);
    assert_eq!(made.version.as_deref(), Some("231212"));
    assert_eq!(made.outcome(), "relaxed to its criterion");
    assert_eq!(made.setting("Functional"), Some("PBE"));
    assert_eq!(made.setting("Smearing"), Some("gaussian, 0.01 eV"));
    assert_eq!(made.steps.len(), 2);
    near(made.steps[0].energy, -8870.1);
    near(made.steps[0].free_energy, -8870.2);
    at(made.steps[0].positions[1], 1.2, 1.25, 1.25);
    near(made.steps[1].energy, -8871.1);
    near(made.steps[1].lattice.map(|l| l.volume()), 127.5);
    near(made.largest_force(1).map(|f| f.0), 0.003);
    assert_eq!(made.steps[1].scf, Some(4));

    // The energy without broadening is right in crystals only.
    let molecule: String = AIMS
        .lines()
        .filter(|l| !l.contains("lattice_vector"))
        .map(|l| l.replace("| Unit cell:", "| No unit cell requested.") + "\n")
        .collect();
    let made = read(&molecule);
    assert!(made.atoms.lattice.is_none());
    near(made.steps[0].energy, -8870.0);
}

#[test]
fn gaussian_frequencies_along_the_axes_of_the_atoms() {
    let made = read(GAUSSIAN);
    assert_eq!(made.program_text(), "Gaussian 16, revision C.01");
    assert_eq!((made.task, made.steps.len()), (Task::Frequencies, 1));
    assert_eq!(made.setting("Method"), Some("B3LYP"));
    assert_eq!(made.setting("Basis set"), Some("6-31G(d)"));
    let step = &made.steps[0];
    near(step.energy, -76.4 * HARTREE);
    at(step.positions[1], 0.76, -0.48, 0.0);
    near(step.forces.as_ref().map(|f| f[0].y), 0.002 * HARTREE / BOHR);

    // The file gives the modes along z of the standard orientation, which
    // is y of the atoms.
    let modes = made.modes.as_ref().unwrap();
    for (a, b) in modes.positions.iter().zip(&step.positions) {
        assert!(a.abs_diff_eq(*b, 1e-9), "{a} {b}");
    }
    let bend = &modes.vectors[0];
    assert!(bend[0].y > 0.1 && bend[0].z.abs() < 1e-9, "{bend:?}");
    assert!(bend[1].x < 0.0 && bend[1].y < 0.0 && bend[1].z.abs() < 1e-9, "{bend:?}");
    let norm: f64 = bend.iter().map(|v| v.length_squared()).sum();
    assert!((norm - 1.0).abs() < 1e-12);
    near(Some(modes.frequencies[0]), 1700.0 * 0.029_979_245_8);
    let phonons = Phonons::of_calculation(&made).unwrap();
    assert!(phonons.is_molecule());
    assert_eq!(phonons.band_count(), 3);
}

#[test]
fn an_orca_relaxation_with_frequencies() {
    let made = read(ORCA);
    assert_eq!(made.version.as_deref(), Some("6.0.1"));
    assert_eq!(made.outcome(), "relaxed to its criterion");
    assert_eq!(made.setting("Method"), Some("B3LYP + D4"));
    assert_eq!(made.setting("Basis set"), Some("def2-SVP"));
    assert_eq!(made.steps.len(), 2);
    near(made.steps[0].energy, -1.16 * HARTREE);
    // Forces point against the gradient.
    near(made.steps[0].forces.as_ref().map(|f| f[0].z), 0.03 * HARTREE / BOHR);
    assert_eq!(made.steps[1].forces, None);
    // Moving and turning the whole is left out.
    let modes = made.modes.as_ref().unwrap();
    assert_eq!(modes.frequencies.len(), 1);
    at(modes.positions[1], 0.0, 0.0, 0.775);
    let half = 0.5f64.sqrt();
    at(modes.vectors[0][0], 0.0, 0.0, half);
    at(modes.vectors[0][1], 0.0, 0.0, -half);
}

/// A run still going, or a file damaged on its way: whatever is left of it,
/// nothing panics, and what is read is whole.
#[test]
fn a_file_cut_or_damaged_anywhere_is_read_or_refused() {
    for (text, kind) in ALL {
        let whole = read(text);
        let atoms = whole.atoms.atoms.len();
        let check = |made: Calculation| {
            assert!(!made.steps.is_empty() && made.steps.len() <= whole.steps.len() + 1);
            for (i, step) in made.steps.iter().enumerate() {
                assert_eq!(step.positions.len(), made.atoms.atoms.len());
                made.structure(i).validate().unwrap();
            }
            made.outcome();
        };
        let mut read = 0;
        for at in (0..text.len()).filter(|&i| text.is_char_boundary(i)) {
            if let Ok(made) = Calculation::read_str(&text[..at]) {
                assert_eq!(made.kind, kind);
                assert!(made.atoms.atoms.len() <= atoms);
                check(made);
                read += 1;
            }
        }
        assert!(read > text.len() / 8, "{kind:?}: {read} of {}", text.len());
        // A line missing, and a line twice.
        let lines: Vec<&str> = text.lines().collect();
        for i in 0..lines.len() {
            let less = [&lines[..i], &lines[i + 1..]].concat().join("\n");
            let more = [&lines[..=i], &lines[i..]].concat().join("\n");
            for text in [less, more] {
                if let Ok(made) = Calculation::read_str(&text) {
                    made.steps.iter().for_each(|s| {
                        assert_eq!(s.positions.len(), made.atoms.atoms.len());
                    });
                    made.outcome();
                }
            }
        }
    }
}

/// The steps play like the frames of a trajectory.
#[test]
fn steps_are_frames() {
    let path = std::env::temp_dir().join(format!("mergen3d-steps-{}.out", std::process::id()));
    std::fs::write(&path, ESPRESSO).unwrap();
    assert_eq!(OutputKind::of_file(&path), Some(OutputKind::Espresso));
    let trajectory = mergen3d_io::Trajectory::open(&path, &ReadOptions::default()).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(trajectory.format, TrajectoryFormat::Calculation);
    assert_eq!(trajectory.frame_count(), 2);
    let frame = trajectory.frame(1).unwrap();
    near(frame.energy, -200.01 * RYDBERG);
    let structure = trajectory.structure(&frame);
    assert!(structure.column(columns::FORCES).is_some());
    near(structure.lattice.map(|l| l.volume()), (10.1 * BOHR).powi(3) / 2.0);
}
