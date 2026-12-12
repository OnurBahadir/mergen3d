//! VASP XDATCAR: the positions of a molecular dynamics or relaxation run,
//! one block per configuration after a POSCAR-like header:
//!
//! ```text
//! SrTiO3
//!    1.0
//!    3.9 0.0 0.0  (three lattice vectors)
//!    …
//!    Sr Ti O
//!    1 1 3
//! Direct configuration=     1
//!   0.0 0.0 0.0  (one line per atom)
//!   …
//! Direct configuration=     2
//! ```
//!
//! Runs whose cell changes (NPT) repeat the header before every block.

use std::io::Read;

use glam::{DMat3, DVec3};
use mergen3d_core::{Lattice, Structure};

use crate::poscar;
use crate::text::Lines;
use crate::trajectory::{
    Data, Frame, LineReader, Scan, parse_rows, short, split_head, three_reals,
};
use crate::{ReadError, WriteError};

/// What every frame of an XDATCAR shares.
#[derive(Debug)]
pub(crate) struct Layout {
    atoms: usize,
    /// Lines from the title to the counts: 7 with a species line, 6 without.
    header_lines: usize,
    /// The header comes again before every frame: the cell changes.
    variable_cell: bool,
    lattice: Lattice,
    /// How Cartesian positions are scaled (the header's scale factors).
    stretch: DVec3,
}

/// `Direct configuration=     1` (or `Cartesian configuration= …`).
pub(crate) fn is_configuration(line: &str) -> bool {
    line.to_ascii_lowercase().contains("configuration")
}

/// The number after `configuration=`.
fn configuration_number(line: &str) -> Option<i64> {
    line.rsplit(['=', ' ']).find(|t| !t.is_empty())?.trim().parse().ok()
}

fn is_cartesian(line: &str) -> bool {
    line.trim_start().starts_with(['c', 'C', 'k', 'K'])
}

/// Reads the header and the first frame.
pub(crate) fn open(
    data: &Data,
    warnings: &mut Vec<String>,
) -> Result<(Layout, Structure, (u64, u64)), ReadError> {
    let mut lines = data.reader(0)?;
    let bad = |message: String| ReadError::parse(message);
    let scan = |error: Scan| match error {
        Scan::Io(error) => ReadError::Io(error),
        Scan::Bad(message) => ReadError::parse(message),
    };
    // Title, scale, three vectors, then the species (VASP 5) and the counts.
    let mut header = Vec::new();
    for _ in 0..6 {
        let line = lines.next_text().map_err(scan)?.ok_or_else(|| bad(ends("the header")))?;
        header.push(line.to_owned());
    }
    let has_species =
        header[5].split_whitespace().next().is_some_and(|t| t.parse::<f64>().is_err());
    if has_species {
        let line = lines.next_text().map_err(scan)?.ok_or_else(|| bad(ends("the atom counts")))?;
        header.push(line.to_owned());
    }
    let header_lines = header.len();
    let atoms: usize = header[header_lines - 1]
        .split_whitespace()
        .map(str::parse::<usize>)
        .sum::<Result<usize, _>>()
        .map_err(|_| bad("the atom counts must be whole numbers".into()))?;
    let config_at = lines.position();
    let config =
        lines.next_text().map_err(scan)?.ok_or_else(|| bad(ends("the first frame")))?.to_owned();
    if !is_configuration(&config) {
        return Err(bad(format!(
            "expected \"Direct configuration=\" after the header, found {:?}",
            short(&config)
        )));
    }
    let found = lines.skip_lines(atoms)?;
    if found < atoms {
        return Err(bad(format!("the first frame ends after {found} of {atoms} positions")));
    }
    let end = lines.position();
    // After a frame comes the next one's configuration line, or, when the
    // cell changes, its header.
    let variable_cell = match lines.next_filled().map_err(scan)? {
        Some((_, line)) => !is_configuration(line),
        None => false,
    };
    let text = data.read((0, end))?;
    let text = String::from_utf8_lossy(&text);
    let (mut first, _) = poscar::read_parts(&text, warnings)?;
    let mut header_text = Lines::new(&text);
    header_text.next_line();
    let (lattice, stretch) = poscar::read_cell(&mut header_text)?;
    if let Some(number) = configuration_number(&config) {
        first.info.push(("configuration".into(), number.to_string()));
    }
    let span = if variable_cell { (0, end) } else { (config_at, end) };
    let layout = Layout { atoms, header_lines, variable_cell, lattice, stretch };
    Ok((layout, first, span))
}

fn ends(what: &str) -> String {
    format!("the file ends before {what}")
}

impl Layout {
    /// Finds the next frame.
    pub(crate) fn scan<R: Read>(
        &self,
        lines: &mut LineReader<R>,
    ) -> Result<Option<(u64, u64)>, Scan> {
        let Some((start, first)) = lines.next_filled()? else { return Ok(None) };
        let config = if self.variable_cell {
            if is_configuration(first) {
                return Err(Scan::Bad("the cell header is missing before it".into()));
            }
            let skipped = lines.skip_lines(self.header_lines - 1)?;
            if skipped < self.header_lines - 1 {
                return Err(Scan::Bad(ends("the end of its header")));
            }
            lines.next_text()?.map(str::to_owned)
        } else {
            Some(first.to_owned())
        };
        match config {
            Some(line) if is_configuration(&line) => {}
            Some(line) => {
                return Err(Scan::Bad(format!(
                    "expected a configuration line, found {:?}",
                    short(&line)
                )));
            }
            None => return Err(Scan::Bad(ends("its configuration line"))),
        }
        let found = lines.skip_lines(self.atoms)?;
        if found < self.atoms {
            return Err(Scan::Bad(format!(
                "the file ends after {found} of {} positions",
                self.atoms
            )));
        }
        Ok(Some((start, lines.position())))
    }

    /// Decodes one frame.
    pub(crate) fn decode(&self, bytes: &[u8]) -> Result<Frame, String> {
        let head_lines = if self.variable_cell { self.header_lines + 1 } else { 1 };
        let (head, rows) = split_head(bytes, head_lines)?;
        let mut lines = Lines::new(head);
        let (lattice, stretch) = if self.variable_cell {
            lines.next_line();
            let (lattice, stretch) = poscar::read_cell(&mut lines).map_err(|e| e.to_string())?;
            for _ in 4..self.header_lines - 1 {
                lines.next_line();
            }
            (Some(lattice), stretch)
        } else {
            (None, self.stretch)
        };
        let config = lines.next_line().ok_or_else(|| ends("the configuration line"))?;
        if !is_configuration(config) {
            return Err(format!("expected a configuration line, found {:?}", short(config)));
        }
        let cartesian = is_cartesian(config);
        let matrix: DMat3 = lattice.unwrap_or(self.lattice).matrix();
        let positions = parse_rows(
            rows,
            || (),
            |_, line| {
                let xyz = three_reals(&mut line.split_ascii_whitespace())
                    .ok_or_else(|| format!("expected three numbers, found {:?}", short(line)))?;
                Ok(if cartesian { xyz * stretch } else { matrix * xyz })
            },
        )?;
        if positions.len() != self.atoms {
            return Err(format!("{} positions, not {}", positions.len(), self.atoms));
        }
        Ok(Frame {
            positions,
            lattice,
            step: configuration_number(config),
            images: None,
            energy: None,
        })
    }
}

/// Writes an XDATCAR frame by frame, so a long run never sits in memory.
/// The first structure gives the title, the species and their order (VASP
/// groups consecutive atoms of one element); the header comes again before
/// every frame when the cell changes along the run.
#[derive(Debug)]
pub struct XdatcarWriter<W> {
    out: W,
    title: String,
    groups: Vec<(mergen3d_core::Element, usize)>,
    lattice: Lattice,
    variable_cell: bool,
    atoms: usize,
    written: usize,
}

impl<W: std::io::Write> XdatcarWriter<W> {
    pub fn new(first: &Structure, variable_cell: bool, out: W) -> Result<Self, WriteError> {
        let lattice = first.lattice.ok_or(WriteError::NeedsLattice("XDATCAR"))?;
        let mut groups: Vec<(mergen3d_core::Element, usize)> = Vec::new();
        for &element in first.atoms.elements() {
            match groups.last_mut() {
                Some((last, count)) if *last == element => *count += 1,
                _ => groups.push((element, 1)),
            }
        }
        let title = crate::text::one_line(&first.title);
        let title = if title.is_empty() { first.formula() } else { title };
        Ok(Self {
            out,
            title,
            groups,
            lattice,
            variable_cell,
            atoms: first.atoms.len(),
            written: 0,
        })
    }

    fn header(&self, text: &mut String, lattice: &Lattice) {
        use std::fmt::Write as _;
        let _ = writeln!(text, "{}", self.title);
        text.push_str("   1.0\n");
        for v in lattice.vectors() {
            let _ = writeln!(text, " {:>15.9} {:>15.9} {:>15.9}", v.x, v.y, v.z);
        }
        for (element, _) in &self.groups {
            let _ = write!(text, " {:>4}", element.symbol());
        }
        text.push('\n');
        for (_, count) in &self.groups {
            let _ = write!(text, " {count:>4}");
        }
        text.push('\n');
    }

    /// Writes the next frame: Cartesian positions in the first structure's
    /// order, and the cell when it changes along the run.
    pub fn frame(
        &mut self,
        lattice: Option<&Lattice>,
        positions: &[DVec3],
    ) -> Result<(), WriteError> {
        use std::fmt::Write as _;
        if positions.len() != self.atoms {
            return Err(WriteError::Unsupported {
                format: crate::Format::Poscar,
                what: format!("a frame of {} atoms in a run of {}", positions.len(), self.atoms),
            });
        }
        let lattice = lattice.copied().unwrap_or(self.lattice);
        let mut text = String::with_capacity(positions.len() * 36 + 256);
        if self.written == 0 || self.variable_cell {
            self.header(&mut text, &lattice);
        }
        self.written += 1;
        let _ = writeln!(text, "Direct configuration= {:>5}", self.written);
        let to_fractional = lattice.matrix().inverse();
        for &p in positions {
            let f = to_fractional * p;
            let _ = writeln!(text, "  {:.8}  {:.8}  {:.8}", f.x, f.y, f.z);
        }
        self.out.write_all(text.as_bytes())?;
        Ok(())
    }

    pub fn finish(mut self) -> Result<W, WriteError> {
        self.out.flush()?;
        Ok(self.out)
    }
}
