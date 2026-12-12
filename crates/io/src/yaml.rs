//! The part of YAML phonopy writes: block mappings and sequences nested by
//! indentation (a sequence may sit at its key's indentation), flow
//! sequences `[ a, b ]`, plain and quoted scalars, and `#` comments. Anchors,
//! tags, multi-line scalars and flow mappings are not read.
//!
//! Only file headers go through here; the long `phonon:` lists of band,
//! mesh and q-point files are scanned by `phonopy` directly.

use glam::DVec3;

use crate::ReadError;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Scalar(String),
    Seq(Vec<Value>),
    Map(Vec<(String, Value)>),
}

impl Value {
    /// The value of `key` in a mapping.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        self.as_str()?.parse().ok()
    }

    pub fn as_usize(&self) -> Option<usize> {
        self.as_str()?.parse().ok()
    }

    pub fn as_seq(&self) -> Option<&[Value]> {
        match self {
            Self::Seq(items) => Some(items),
            _ => None,
        }
    }

    /// A sequence of three numbers.
    pub fn as_vec3(&self) -> Option<DVec3> {
        match self.as_seq()? {
            [x, y, z] => Some(DVec3::new(x.as_f64()?, y.as_f64()?, z.as_f64()?)),
            _ => None,
        }
    }
}

struct Line<'a> {
    indent: usize,
    text: &'a str,
    number: usize,
}

/// Parses `text`, whose first line is line `first` of the file (for error
/// messages).
pub fn parse(text: &str, first: usize) -> Result<Value, ReadError> {
    let mut lines: Vec<Line> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let without = strip_comment(raw.strip_suffix('\r').unwrap_or(raw)).trim_end();
        let text = without.trim_start();
        if text.is_empty() || text == "---" || text == "..." {
            continue;
        }
        if without.starts_with('\t') {
            return Err(ReadError::at(first + i, "tabs cannot indent YAML"));
        }
        lines.push(Line { indent: without.len() - text.len(), text, number: first + i });
    }
    if lines.is_empty() {
        return Ok(Value::Null);
    }
    let mut at = 0;
    let indent = lines[0].indent;
    let value = block(&mut lines, &mut at, indent)?;
    match lines.get(at) {
        None => Ok(value),
        Some(line) => Err(ReadError::at(line.number, "this line is not indented as expected")),
    }
}

fn is_item(text: &str) -> bool {
    text == "-" || text.starts_with("- ")
}

fn block(lines: &mut [Line], at: &mut usize, indent: usize) -> Result<Value, ReadError> {
    if is_item(lines[*at].text) { sequence(lines, at, indent) } else { mapping(lines, at, indent) }
}

fn sequence(lines: &mut [Line], at: &mut usize, indent: usize) -> Result<Value, ReadError> {
    let mut items = Vec::new();
    while let Some(line) = lines.get(*at)
        && line.indent == indent
        && is_item(line.text)
    {
        let rest = line.text[1..].trim_start();
        let column = indent + (line.text.len() - rest.len());
        if rest.is_empty() {
            *at += 1;
            items.push(nested(lines, at, indent)?);
        } else if is_item(rest) || key_value(rest).is_some() {
            // `- key: value` starts a mapping (or `- - x` a sequence) whose
            // entries line up with `key`.
            let line = &mut lines[*at];
            line.indent = column;
            line.text = rest;
            items.push(block(lines, at, column)?);
        } else {
            items.push(inline(rest).map_err(|m| ReadError::at(line.number, m))?);
            *at += 1;
        }
    }
    Ok(Value::Seq(items))
}

fn mapping(lines: &mut [Line], at: &mut usize, indent: usize) -> Result<Value, ReadError> {
    let mut entries = Vec::new();
    while let Some(line) = lines.get(*at)
        && line.indent == indent
        && !is_item(line.text)
    {
        let number = line.number;
        let (key, rest) =
            key_value(line.text).ok_or_else(|| ReadError::at(number, "expected `key: value`"))?;
        let key = unquote(key).to_owned();
        *at += 1;
        let value = if rest.is_empty() {
            // A sequence may sit at its key's indentation.
            match lines.get(*at) {
                Some(next) if next.indent == indent && is_item(next.text) => {
                    sequence(lines, at, indent)?
                }
                _ => nested(lines, at, indent)?,
            }
        } else {
            inline(rest).map_err(|m| ReadError::at(number, m))?
        };
        entries.push((key, value));
    }
    Ok(Value::Map(entries))
}

/// The block indented deeper than `indent` that follows, or null.
fn nested(lines: &mut [Line], at: &mut usize, indent: usize) -> Result<Value, ReadError> {
    match lines.get(*at) {
        Some(next) if next.indent > indent => {
            let deeper = next.indent;
            block(lines, at, deeper)
        }
        _ => Ok(Value::Null),
    }
}

/// `key: value` or `key:`, split at the first colon followed by a space or
/// the end, outside quotes and brackets.
fn key_value(text: &str) -> Option<(&str, &str)> {
    let bytes = text.as_bytes();
    let (mut quote, mut depth) = (None, 0usize);
    for (i, &b) in bytes.iter().enumerate() {
        match (quote, b) {
            (Some(q), _) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'\'' | b'"') if i == 0 => quote = Some(b),
            (None, b'[') => depth += 1,
            (None, b']') => depth = depth.saturating_sub(1),
            (None, b':') if depth == 0 && bytes.get(i + 1).is_none_or(|c| *c == b' ') => {
                return Some((text[..i].trim(), text[i + 1..].trim()));
            }
            _ => {}
        }
    }
    None
}

/// A scalar or a flow sequence on one line.
fn inline(text: &str) -> Result<Value, String> {
    if text.starts_with('[') {
        let (value, rest) = flow(text)?;
        if !rest.trim().is_empty() {
            return Err(format!("unexpected {:?} after a list", rest.trim()));
        }
        Ok(value)
    } else if text.starts_with('{') {
        Err("flow mappings `{ … }` are not read".into())
    } else {
        Ok(Value::Scalar(unquote(text).to_owned()))
    }
}

/// A flow sequence at the start of `text`, and what follows it.
fn flow(text: &str) -> Result<(Value, &str), String> {
    let mut rest = text[1..].trim_start();
    let mut items = Vec::new();
    loop {
        if let Some(after) = rest.strip_prefix(']') {
            return Ok((Value::Seq(items), after));
        }
        let (item, after) = if rest.starts_with('[') {
            flow(rest)?
        } else {
            let end = scalar_end(rest).ok_or("a list is not closed")?;
            (Value::Scalar(unquote(rest[..end].trim()).to_owned()), &rest[end..])
        };
        items.push(item);
        rest = after.trim_start();
        if let Some(after) = rest.strip_prefix(',') {
            rest = after.trim_start();
        } else if !rest.starts_with(']') {
            return Err("a list is not closed".into());
        }
    }
}

/// Where a scalar inside a flow sequence ends: at a `,` or `]` outside
/// quotes.
fn scalar_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in text.bytes().enumerate() {
        match (quote, b) {
            (Some(q), _) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'\'' | b'"') => quote = Some(b),
            (None, b',' | b']') => return Some(i),
            _ => {}
        }
    }
    None
}

/// `'text'` or `"text"` without its quotes; plain text as it is.
fn unquote(text: &str) -> &str {
    let quoted = text.len() >= 2
        && ((text.starts_with('\'') && text.ends_with('\''))
            || (text.starts_with('"') && text.ends_with('"')));
    if quoted { &text[1..text.len() - 1] } else { text }
}

/// The line without a `#` comment: a `#` at the start or after a space,
/// outside quotes.
pub fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut quote = None;
    for (i, &b) in bytes.iter().enumerate() {
        match (quote, b) {
            (Some(q), _) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'\'' | b'"') => quote = Some(b),
            (None, b'#') if i == 0 || bytes[i - 1] == b' ' => return &line[..i],
            _ => {}
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "\
calculator: qe
length_unit: au
nqpoint: 3
segment_nqpoint:
- 2
- 1
labels:
- [ '$\\Gamma$', 'X' ]
reciprocal_lattice:
- [  -0.17730496,   0.17730496,   0.17730496 ] # a*
natom: 2
lattice:
- [     0.0,     2.82,     2.82 ] # a
points:
- symbol: Na # 1
  coordinates: [  0.0,  0.0,  0.0 ]
  mass: 22.989769
- symbol: Cl # 2
  coordinates: [  0.5,  0.5,  0.5 ]
  mass: 35.453000
primitive_cell:
  lattice:
  - [ 1, 2, 3 ] # a
  points:
  - symbol: \"O\"
    mass: 15.999
band:
- # 1
  frequency: 1.5
  eigenvector:
  - # atom 1
    - [ 0.1, -0.2 ]
";

    #[test]
    fn phonopy_headers_parse() {
        let v = parse(HEADER, 1).unwrap();
        assert_eq!(v.get("length_unit").and_then(Value::as_str), Some("au"));
        assert_eq!(v.get("nqpoint").and_then(Value::as_usize), Some(3));
        let segments = v.get("segment_nqpoint").and_then(Value::as_seq).unwrap();
        assert_eq!(segments.len(), 2);
        let labels = v.get("labels").and_then(Value::as_seq).unwrap();
        let pair = labels[0].as_seq().unwrap();
        assert_eq!(pair[0].as_str(), Some("$\\Gamma$"));
        let reciprocal = v.get("reciprocal_lattice").and_then(Value::as_seq).unwrap();
        assert_eq!(reciprocal[0].as_vec3().unwrap().x, -0.17730496);
        let points = v.get("points").and_then(Value::as_seq).unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[1].get("symbol").and_then(Value::as_str), Some("Cl"));
        assert_eq!(points[1].get("coordinates").and_then(Value::as_vec3), Some(DVec3::splat(0.5)));
        assert_eq!(points[1].get("mass").and_then(Value::as_f64), Some(35.453));
        let primitive = v.get("primitive_cell").unwrap();
        let lattice = primitive.get("lattice").and_then(Value::as_seq).unwrap();
        assert_eq!(lattice[0].as_vec3(), Some(DVec3::new(1.0, 2.0, 3.0)));
        let o = &primitive.get("points").and_then(Value::as_seq).unwrap()[0];
        assert_eq!(o.get("symbol").and_then(Value::as_str), Some("O"));
        let band = &v.get("band").and_then(Value::as_seq).unwrap()[0];
        assert_eq!(band.get("frequency").and_then(Value::as_f64), Some(1.5));
        let atom = &band.get("eigenvector").and_then(Value::as_seq).unwrap()[0];
        let row = &atom.as_seq().unwrap()[0];
        assert_eq!(row.as_seq().unwrap()[1].as_f64(), Some(-0.2));
    }

    #[test]
    fn comments_and_quotes() {
        assert_eq!(strip_comment("a: 'x # y' # z"), "a: 'x # y' ");
        assert_eq!(strip_comment("a: b#c"), "a: b#c");
        assert_eq!(key_value("q-position: [ 0.5, 0, 0 ]"), Some(("q-position", "[ 0.5, 0, 0 ]")));
        assert_eq!(key_value("'a:b': c"), Some(("'a:b'", "c")));
        assert_eq!(key_value("- [ 1, 2 ]"), None);
        let nested = inline("[ [ 1, 2 ], [ 'x, y', \"z\" ] ]").unwrap();
        let items = nested.as_seq().unwrap();
        assert_eq!(items[1].as_seq().unwrap()[0].as_str(), Some("x, y"));
        assert!(inline("[ 1, 2").is_err());
    }

    #[test]
    fn bad_indentation_is_an_error() {
        assert!(parse("a:\n  b: 1\n c: 2\n", 1).is_err());
        assert!(parse("a: 1\n\tb: 2\n", 1).is_err());
    }
}
