//! A structure as JSON, exactly: the record a project keeps of a structure
//! edited or built here, which no file it came from holds any more. Every
//! number reads back as written (lattice vectors, positions, displacement
//! parameters, symmetry operations, per-atom columns), so a structure
//! saved and opened again is the same structure.

use anyhow::{Context as _, Result, bail};
use glam::DVec3;
use mergen3d_core::{
    Atoms, Bond, BondOrder, Column, ColumnData, DeclaredSymmetry, Element, Lattice, Site,
    Structure, SymOp,
};
use serde_json::{Value, json};

/// `format` of a record.
const FORMAT: &str = "mergen3d-structure";
/// Version of the record this build writes.
const VERSION: u64 = 1;

/// `structure` as a record, ready to write.
pub fn to_bytes(structure: &Structure) -> Vec<u8> {
    serde_json::to_vec(&to_json(structure)).expect("a record is plain JSON")
}

/// Reads a record back.
pub fn from_bytes(bytes: &[u8]) -> Result<Structure> {
    let value: Value = serde_json::from_slice(bytes).context("the structure record is damaged")?;
    from_json(&value)
}

fn vector(v: DVec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn to_json(structure: &Structure) -> Value {
    let atoms = &structure.atoms;
    let positions: Vec<f64> = atoms.positions().iter().flat_map(|p| [p.x, p.y, p.z]).collect();
    let elements: Vec<u8> = atoms.elements().iter().map(|e| e.z()).collect();
    let sites: Vec<Value> = structure
        .sites
        .iter()
        .map(|s| {
            json!({
                "label": s.label,
                "z": s.element.z(),
                "occupancy": s.occupancy,
                "oxidation": s.oxidation,
                "fract": s.fract.map(vector),
                "u_iso": s.u_iso,
                "u_aniso": s.u_aniso,
            })
        })
        .collect();
    let bonds: Vec<Value> =
        structure.bonds.iter().map(|b| json!([b.a, b.b, b.order.mol_code()])).collect();
    let symmetry = structure.symmetry.as_ref().map(|s| {
        let ops: Vec<Value> = s
            .ops
            .iter()
            .map(|op| {
                let [t0, t1, t2] = op.translation.to_array();
                json!({ "rotation": op.rotation, "translation": [t0, t1, t2] })
            })
            .collect();
        json!({ "hm": s.hm_symbol, "hall": s.hall_symbol, "number": s.number, "ops": ops })
    });
    let columns: Vec<Value> = structure
        .columns
        .iter()
        .map(|c| match &c.data {
            ColumnData::Real { width, values } => {
                json!({ "name": c.name, "kind": "real", "width": width, "values": values })
            }
            ColumnData::Integer { width, values } => {
                json!({ "name": c.name, "kind": "integer", "width": width, "values": values })
            }
            ColumnData::Logical { width, values } => {
                json!({ "name": c.name, "kind": "logical", "width": width, "values": values })
            }
            ColumnData::Text(values) => json!({ "name": c.name, "kind": "text", "values": values }),
        })
        .collect();
    json!({
        "format": FORMAT,
        "version": VERSION,
        "title": structure.title,
        "lattice": structure.lattice.map(|l| l.vectors().map(vector).to_vec()),
        "pbc": structure.pbc,
        "sites": sites,
        "atoms": {
            "positions": positions,
            "z": elements,
            "occupancy": atoms.occupancies(),
            "site": atoms.sites(),
        },
        "bonds": bonds,
        "symmetry": symmetry,
        "columns": columns,
        "info": structure.info,
    })
}

fn f64_of(value: &Value, what: &str) -> Result<f64> {
    value.as_f64().with_context(|| format!("{what} is not a number"))
}

fn vector_of(value: &Value, what: &str) -> Result<DVec3> {
    match value.as_array().map(Vec::as_slice) {
        Some([x, y, z]) => Ok(DVec3::new(f64_of(x, what)?, f64_of(y, what)?, f64_of(z, what)?)),
        _ => bail!("{what} is not three numbers"),
    }
}

fn element_of(value: &Value) -> Result<Element> {
    value
        .as_u64()
        .and_then(|z| u8::try_from(z).ok())
        .and_then(Element::new)
        .with_context(|| format!("{value} is not an atomic number"))
}

fn array<'a>(value: &'a Value, what: &str) -> Result<&'a [Value]> {
    value.as_array().map(Vec::as_slice).with_context(|| format!("{what} is not a list"))
}

fn from_json(value: &Value) -> Result<Structure> {
    if value["format"] != FORMAT {
        bail!("this is not a MERGEN3D structure record");
    }
    if value["version"].as_u64().unwrap_or(0) > VERSION {
        bail!("the structure record was written by a newer MERGEN3D");
    }
    let lattice = match &value["lattice"] {
        Value::Null => None,
        vectors => {
            let vectors = array(vectors, "the lattice")?;
            let [a, b, c] = vectors else { bail!("the lattice is not three vectors") };
            let a = vector_of(a, "a lattice vector")?;
            let b = vector_of(b, "a lattice vector")?;
            let c = vector_of(c, "a lattice vector")?;
            Some(Lattice::new(a, b, c).context("the lattice is degenerate")?)
        }
    };
    let pbc = match value["pbc"].as_array().map(Vec::as_slice) {
        Some([a, b, c]) => [a, b, c].map(|v| v.as_bool().unwrap_or(false)),
        _ => [lattice.is_some(); 3],
    };
    let mut sites = Vec::new();
    for site in array(&value["sites"], "the sites")? {
        let label = site["label"].as_str().unwrap_or_default().to_owned();
        let mut read = Site::new(label, element_of(&site["z"])?);
        read.occupancy = site["occupancy"].as_f64().unwrap_or(1.0);
        read.oxidation = site["oxidation"].as_i64().and_then(|o| i8::try_from(o).ok());
        read.fract = match &site["fract"] {
            Value::Null => None,
            fract => Some(vector_of(fract, "a site position")?),
        };
        read.u_iso = site["u_iso"].as_f64();
        read.u_aniso = match site["u_aniso"].as_array() {
            Some(u) if u.len() == 6 => {
                let mut values = [0.0; 6];
                for (to, from) in values.iter_mut().zip(u) {
                    *to = f64_of(from, "a displacement parameter")?;
                }
                Some(values)
            }
            _ => None,
        };
        sites.push(read);
    }
    let atoms_value = &value["atoms"];
    let positions = array(&atoms_value["positions"], "the positions")?;
    let elements = array(&atoms_value["z"], "the elements")?;
    let occupancies = array(&atoms_value["occupancy"], "the occupancies")?;
    let site_of = array(&atoms_value["site"], "the atom sites")?;
    let n = elements.len();
    if positions.len() != 3 * n || occupancies.len() != n || site_of.len() != n {
        bail!("the atom lists differ in length");
    }
    let mut atoms = Atoms::with_capacity(n);
    for i in 0..n {
        let p = DVec3::new(
            f64_of(&positions[3 * i], "a position")?,
            f64_of(&positions[3 * i + 1], "a position")?,
            f64_of(&positions[3 * i + 2], "a position")?,
        );
        let occupancy = f64_of(&occupancies[i], "an occupancy")? as f32;
        let site = site_of[i]
            .as_u64()
            .and_then(|s| u32::try_from(s).ok())
            .context("an atom's site is not a number")?;
        atoms.push(p, element_of(&elements[i])?, occupancy, site);
    }
    let mut bonds = Vec::new();
    for bond in array(&value["bonds"], "the bonds")? {
        let numbers: Vec<u64> = array(bond, "a bond")?.iter().filter_map(Value::as_u64).collect();
        let [a, b, code] = numbers[..] else { bail!("a bond is not two atoms and an order") };
        bonds.push(Bond {
            a: u32::try_from(a)?,
            b: u32::try_from(b)?,
            order: BondOrder::from_mol_code(u8::try_from(code)?),
        });
    }
    let symmetry = match &value["symmetry"] {
        Value::Null => None,
        s => {
            let mut ops = Vec::new();
            for op in array(&s["ops"], "the symmetry operations")? {
                let rows = array(&op["rotation"], "a rotation")?;
                let mut rotation = [[0; 3]; 3];
                for (row, from) in rotation.iter_mut().zip(rows) {
                    let from = array(from, "a rotation row")?;
                    if from.len() != 3 {
                        bail!("a rotation row is not three numbers");
                    }
                    for (to, from) in row.iter_mut().zip(from) {
                        *to = from
                            .as_i64()
                            .and_then(|v| i32::try_from(v).ok())
                            .context("a rotation entry is not an integer")?;
                    }
                }
                let translation = vector_of(&op["translation"], "a translation")?;
                ops.push(SymOp { rotation, translation });
            }
            Some(DeclaredSymmetry {
                hm_symbol: s["hm"].as_str().map(str::to_owned),
                hall_symbol: s["hall"].as_str().map(str::to_owned),
                number: s["number"].as_u64().and_then(|n| u16::try_from(n).ok()),
                ops,
            })
        }
    };
    let mut columns = Vec::new();
    for column in array(&value["columns"], "the columns")? {
        let name = column["name"].as_str().unwrap_or_default().to_owned();
        let width = column["width"].as_u64().unwrap_or(1) as usize;
        let values = array(&column["values"], "column values")?;
        let data = match column["kind"].as_str() {
            Some("real") => ColumnData::Real {
                width,
                values: values
                    .iter()
                    .map(|v| f64_of(v, "a column value"))
                    .collect::<Result<_>>()?,
            },
            Some("integer") => ColumnData::Integer {
                width,
                values: values
                    .iter()
                    .map(|v| v.as_i64().context("a column value is not an integer"))
                    .collect::<Result<_>>()?,
            },
            Some("logical") => ColumnData::Logical {
                width,
                values: values
                    .iter()
                    .map(|v| v.as_bool().context("a column value is not true or false"))
                    .collect::<Result<_>>()?,
            },
            Some("text") => ColumnData::Text(
                values.iter().map(|v| v.as_str().unwrap_or_default().to_owned()).collect(),
            ),
            _ => bail!("column {name:?} has no known kind"),
        };
        columns.push(Column { name, data });
    }
    let info = array(&value["info"], "the file's data")?
        .iter()
        .filter_map(|pair| match pair.as_array().map(Vec::as_slice) {
            Some([k, v]) => Some((k.as_str()?.to_owned(), v.as_str()?.to_owned())),
            _ => None,
        })
        .collect();
    let structure = Structure {
        title: value["title"].as_str().unwrap_or_default().to_owned(),
        lattice,
        pbc,
        sites,
        atoms,
        bonds,
        symmetry,
        columns,
        info,
    };
    structure.validate().context("the structure record does not hold together")?;
    Ok(structure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::{ExpandOptions, LatticeParameters};

    /// A crystal with everything a record keeps: odd numbers, displacement
    /// parameters, a charge, operations, bonds, columns and file data.
    fn everything() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 5.123_456_789_012_3,
            b: 6.1,
            c: 7.000_000_000_000_1,
            alpha: 90.0,
            beta: 101.234_567,
            gamma: 90.0,
        })
        .unwrap();
        let ops = ["x,y,z", "-x,y+1/2,-z+1/2", "-x,-y,-z", "x,-y+1/2,z+1/2"]
            .map(|t| SymOp::parse(t).unwrap())
            .to_vec();
        let symmetry = DeclaredSymmetry {
            hm_symbol: Some("P 1 21/c 1".into()),
            hall_symbol: Some("-P 2ybc".into()),
            number: Some(14),
            ops,
        };
        let mut fe = Site::new("Fe1", Element::from_symbol("Fe").unwrap()).at(DVec3::new(
            0.1,
            1.0 / 3.0,
            0.271_828_182_845_904_5,
        ));
        fe.oxidation = Some(3);
        fe.u_aniso = Some([0.011, 0.012, 0.013, 0.001, -0.002, 0.000_3]);
        fe.occupancy = 0.75;
        let mut o = Site::new("O1", Element::O).at(DVec3::new(0.7, 0.2, 0.9));
        o.u_iso = Some(0.021);
        let mut s = Structure::from_asymmetric_unit(
            "everything",
            lattice,
            vec![fe, o],
            symmetry,
            ExpandOptions::default(),
        );
        let n = s.atoms.len();
        s.bonds = vec![Bond { a: 0, b: 4, order: BondOrder::Double }];
        s.columns = vec![
            Column {
                name: "selective_dynamics".into(),
                data: ColumnData::Logical { width: 3, values: vec![true; 3 * n] },
            },
            Column {
                name: "forces".into(),
                data: ColumnData::Real {
                    width: 3,
                    values: (0..3 * n).map(|i| i as f64 * 0.1).collect(),
                },
            },
            Column {
                name: "id".into(),
                data: ColumnData::Integer { width: 1, values: (0..n as i64).collect() },
            },
            Column { name: "tag".into(), data: ColumnData::Text(vec!["a".into(); n]) },
        ];
        s.info = vec![("source".into(), "test".into())];
        s
    }

    #[test]
    fn records_read_back_exactly() {
        let s = everything();
        assert_eq!(from_bytes(&to_bytes(&s)).unwrap(), s);
        let mut water = Structure::molecule("water");
        let o = water.element_site(Element::O);
        water.push_atom(DVec3::new(0.1, -0.2, 1e-17), o);
        assert_eq!(from_bytes(&to_bytes(&water)).unwrap(), water);
        let empty = Structure::molecule("");
        assert_eq!(from_bytes(&to_bytes(&empty)).unwrap(), empty);
    }

    #[test]
    fn damaged_records_are_refused() {
        assert!(from_bytes(b"{}").is_err());
        assert!(from_bytes(b"not json").is_err());
        let mut value = to_json(&everything());
        value["atoms"]["site"] = json!([0]);
        assert!(from_json(&value).is_err());
        let mut value = to_json(&everything());
        value["atoms"]["site"][0] = json!(99);
        assert!(from_json(&value).is_err(), "an atom on a missing site");
    }
}
