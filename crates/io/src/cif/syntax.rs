//! CIF syntax (1.1 and the parts of 2.0 that crystal structures use):
//! data blocks, tags, `loop_`s and values: bare words, 'quoted' and
//! "quoted" strings, `;` text fields, CIF 2.0 triple-quoted strings, and
//! CIF 2.0 lists/tables (kept as raw text).

use std::fmt;

/// One value. Bare `?` (unknown) and `.` (inapplicable) are [`Value::missing`].
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub text: String,
    pub quoted: bool,
}

impl Value {
    fn bare(text: &str) -> Self {
        Self { text: text.to_owned(), quoted: false }
    }

    pub fn missing(&self) -> bool {
        !self.quoted && (self.text == "?" || self.text == ".")
    }

    /// The text, or `None` for `?`/`.`.
    pub fn as_str(&self) -> Option<&str> {
        (!self.missing()).then_some(self.text.as_str())
    }

    /// A number, ignoring a standard uncertainty: `3.905(2)` → 3.905.
    pub fn as_f64(&self) -> Option<f64> {
        parse_number(self.as_str()?)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// `3.905(2)` → 3.905, `-.5` → -0.5, `1/3` → 0.333…
pub fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let text = match text.find('(') {
        Some(i) if text.ends_with(')') => &text[..i],
        _ => text,
    };
    if let Some((num, den)) = text.split_once('/') {
        let den: f64 = den.parse().ok()?;
        return (den != 0.0).then(|| num.parse::<f64>().ok().map(|n| n / den)).flatten();
    }
    text.parse().ok()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loop {
    /// Normalized tags (see [`normalize_tag`]).
    pub tags: Vec<String>,
    /// Row-major values; `values.len()` is a multiple of `tags.len()`.
    pub values: Vec<Value>,
}

impl Loop {
    pub fn rows(&self) -> usize {
        self.values.len() / self.tags.len().max(1)
    }

    pub fn column(&self, tag: &str) -> Option<usize> {
        self.tags.iter().position(|t| t == tag)
    }

    pub fn get(&self, row: usize, column: usize) -> &Value {
        &self.values[row * self.tags.len() + column]
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub name: String,
    /// Single-valued items, in file order.
    pub items: Vec<(String, Value)>,
    pub loops: Vec<Loop>,
}

impl Block {
    pub fn item(&self, tag: &str) -> Option<&Value> {
        self.items.iter().find(|(t, _)| t == tag).map(|(_, v)| v)
    }

    /// The first of `tags` that is present and not `?`/`.`.
    pub fn first_item(&self, tags: &[&str]) -> Option<&Value> {
        tags.iter().filter_map(|t| self.item(t)).find(|v| !v.missing())
    }

    /// The loop holding `tag`.
    pub fn loop_with(&self, tag: &str) -> Option<&Loop> {
        self.loops.iter().find(|l| l.column(tag).is_some())
    }

    /// Values of `tag` whether it is looped or a single item.
    pub fn column_values(&self, tag: &str) -> Vec<&Value> {
        if let Some(l) = self.loop_with(tag) {
            let c = l.column(tag).expect("loop_with found it");
            (0..l.rows()).map(|r| l.get(r, c)).collect()
        } else {
            self.item(tag).into_iter().collect()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {message}")]
pub struct SyntaxError {
    pub line: usize,
    pub message: String,
}

/// Lowercase, with DDLm's `category.attribute` written as `category_attribute`.
pub fn normalize_tag(tag: &str) -> String {
    tag.to_ascii_lowercase().replace('.', "_")
}

#[derive(Debug, PartialEq)]
enum Token {
    Data(String),
    Loop,
    Save,
    Global,
    Stop,
    Tag(String),
    Value(Value),
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, pos: 0, line: 1 }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn at_line_start(&self) -> bool {
        self.pos == 0 || self.text.as_bytes()[self.pos - 1] == b'\n'
    }

    fn advance(&mut self, n: usize) {
        self.line += self.text[self.pos..self.pos + n].matches('\n').count();
        self.pos += n;
    }

    fn error(&self, message: impl Into<String>) -> SyntaxError {
        SyntaxError { line: self.line, message: message.into() }
    }

    /// Next token and the line it starts on.
    fn next(&mut self) -> Result<Option<(usize, Token)>, SyntaxError> {
        loop {
            let rest = self.rest();
            let Some(c) = rest.chars().next() else { return Ok(None) };
            if c.is_whitespace() {
                self.advance(c.len_utf8());
            } else if c == '#' {
                let end = rest.find('\n').unwrap_or(rest.len());
                self.advance(end);
            } else {
                break;
            }
        }
        let line = self.line;
        let rest = self.rest();
        let first = rest.as_bytes()[0];

        if first == b';' && self.at_line_start() {
            // Text field: up to the next line that starts with ';'.
            let body = &rest[1..];
            let end = body.find("\n;").ok_or_else(|| self.error("unterminated ; text field"))?;
            let text = body[..end].trim_end_matches('\r');
            let text =
                text.strip_prefix("\r\n").or_else(|| text.strip_prefix('\n')).unwrap_or(text);
            let text = text.to_owned();
            self.advance(1 + end + 2);
            return Ok(Some((line, Token::Value(Value { text, quoted: true }))));
        }
        if rest.starts_with("'''") || rest.starts_with("\"\"\"") {
            let delimiter = &rest[..3];
            let end = rest[3..]
                .find(delimiter)
                .ok_or_else(|| self.error("unterminated triple-quoted string"))?;
            let text = rest[3..3 + end].to_owned();
            self.advance(3 + end + 3);
            return Ok(Some((line, Token::Value(Value { text, quoted: true }))));
        }
        if first == b'\'' || first == b'"' {
            // Ends at the same quote followed by whitespace or end of input.
            let quote = first as char;
            let bytes = rest.as_bytes();
            let mut i = 1;
            loop {
                match bytes.get(i) {
                    None | Some(b'\n') => return Err(self.error("unterminated quoted string")),
                    Some(&b)
                        if b as char == quote
                            && bytes.get(i + 1).is_none_or(|n| n.is_ascii_whitespace()) =>
                    {
                        break;
                    }
                    _ => {}
                }
                i += 1;
            }
            let text = rest[1..i].to_owned();
            self.advance(i + 1);
            return Ok(Some((line, Token::Value(Value { text, quoted: true }))));
        }
        if first == b'[' || first == b'{' {
            // CIF 2.0 list or table: keep the raw text up to the matching bracket.
            let mut depth = 0usize;
            let mut end = None;
            for (i, b) in rest.bytes().enumerate() {
                match b {
                    b'[' | b'{' => depth += 1,
                    b']' | b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(i + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let end = end.ok_or_else(|| self.error("unterminated list or table"))?;
            let text = rest[..end].to_owned();
            self.advance(end);
            return Ok(Some((line, Token::Value(Value { text, quoted: true }))));
        }

        let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
        let word = &rest[..end];
        self.advance(end);
        let lower = word.to_ascii_lowercase();
        let token = if let Some(name) = lower.strip_prefix("data_").map(|_| &word[5..]) {
            Token::Data(name.to_owned())
        } else if lower == "loop_" {
            Token::Loop
        } else if lower.starts_with("save_") {
            Token::Save
        } else if lower == "global_" {
            Token::Global
        } else if lower == "stop_" {
            Token::Stop
        } else if word.starts_with('_') {
            Token::Tag(normalize_tag(word))
        } else {
            Token::Value(Value::bare(word))
        };
        Ok(Some((line, token)))
    }
}

/// Parses a CIF file into its data blocks. Save frames (dictionaries) are
/// skipped.
pub fn parse(text: &str) -> Result<Vec<Block>, SyntaxError> {
    let mut lexer = Lexer::new(text);
    let mut blocks: Vec<Block> = Vec::new();
    let mut pending: Option<(usize, Token)> = None;
    let mut in_save = false;

    let next = |lexer: &mut Lexer<'_>, pending: &mut Option<(usize, Token)>| {
        if let Some(token) = pending.take() { Ok(Some(token)) } else { lexer.next() }
    };

    while let Some((line, token)) = next(&mut lexer, &mut pending)? {
        if in_save {
            if token == Token::Save {
                in_save = false;
            }
            continue;
        }
        match token {
            Token::Data(name) => blocks.push(Block { name, ..Block::default() }),
            Token::Global => blocks.push(Block { name: "global_".into(), ..Block::default() }),
            Token::Save => in_save = true,
            Token::Stop => {}
            Token::Tag(tag) => {
                let block = current(&mut blocks, line)?;
                match next(&mut lexer, &mut pending)? {
                    Some((_, Token::Value(value))) => block.items.push((tag, value)),
                    other => {
                        return Err(SyntaxError {
                            line,
                            message: format!("{tag} has no value (found {:?})", other.map(|t| t.1)),
                        });
                    }
                }
            }
            Token::Loop => {
                let mut l = Loop::default();
                loop {
                    match next(&mut lexer, &mut pending)? {
                        Some((_, Token::Tag(tag))) => l.tags.push(tag),
                        other => {
                            pending = other;
                            break;
                        }
                    }
                }
                if l.tags.is_empty() {
                    return Err(SyntaxError { line, message: "loop_ without tags".into() });
                }
                loop {
                    match next(&mut lexer, &mut pending)? {
                        Some((_, Token::Value(value))) => l.values.push(value),
                        other => {
                            pending = other;
                            break;
                        }
                    }
                }
                if l.values.len() % l.tags.len() != 0 {
                    return Err(SyntaxError {
                        line,
                        message: format!(
                            "loop with {} tags has {} values, not a whole number of rows",
                            l.tags.len(),
                            l.values.len()
                        ),
                    });
                }
                current(&mut blocks, line)?.loops.push(l);
            }
            Token::Value(value) => {
                return Err(SyntaxError {
                    line,
                    message: format!("value {:?} without a tag", value.text),
                });
            }
        }
    }
    Ok(blocks)
}

fn current(blocks: &mut [Block], line: usize) -> Result<&mut Block, SyntaxError> {
    blocks
        .last_mut()
        .ok_or(SyntaxError { line, message: "data before the first data_ block".into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
#\\#CIF_2.0
# comment
data_test
_cell_length_a   3.905(2)
_chemical_name_common 'strontium titanate'
_publ_section_title
;
Line one
 line 'two'
;
_symmetry_space_group_name_H-M 'P m -3 m'
_journal_name 'O'Keeffe's journal'
loop_
_symmetry_equiv_pos_as_xyz
'x, y, z'
\"-x, -y, -z\"
loop_
_atom_site_label
_atom_site.fract_x
_atom_site_occupancy
Sr1 0 1
O1 0.5 ?
_note '''triple
quoted'''
_list [1 [2 3]]
data_second
_cell_length_a 4
";

    #[test]
    fn parses_blocks_items_and_loops() {
        let blocks = parse(SAMPLE).unwrap();
        assert_eq!(blocks.len(), 2);
        let b = &blocks[0];
        assert_eq!(b.name, "test");
        assert_eq!(b.item("_cell_length_a").unwrap().as_f64(), Some(3.905));
        assert_eq!(b.item("_chemical_name_common").unwrap().text, "strontium titanate");
        assert_eq!(b.item("_publ_section_title").unwrap().text, "Line one\n line 'two'");
        assert_eq!(b.item("_journal_name").unwrap().text, "O'Keeffe's journal");
        assert_eq!(b.item("_symmetry_space_group_name_h-m").unwrap().text, "P m -3 m");
        assert_eq!(b.item("_note").unwrap().text, "triple\nquoted");
        assert_eq!(b.item("_list").unwrap().text, "[1 [2 3]]");

        let ops = b.column_values("_symmetry_equiv_pos_as_xyz");
        assert_eq!(
            ops.iter().map(|v| v.text.as_str()).collect::<Vec<_>>(),
            ["x, y, z", "-x, -y, -z"]
        );
        let sites = b.loop_with("_atom_site_label").unwrap();
        assert_eq!(sites.rows(), 2);
        let x = sites.column("_atom_site_fract_x").unwrap();
        assert_eq!(sites.get(1, x).as_f64(), Some(0.5));
        let occ = sites.column("_atom_site_occupancy").unwrap();
        assert!(sites.get(1, occ).missing());
        assert_eq!(blocks[1].item("_cell_length_a").unwrap().as_f64(), Some(4.0));
    }

    #[test]
    fn reports_line_numbers() {
        let err = parse("data_x\n_a 1\nloop_\n_b\n_c\n1 2 3\n").unwrap_err();
        assert_eq!(err.line, 3);
        let err = parse("data_x\n_a 'open\n").unwrap_err();
        assert_eq!(err.line, 2);
        assert!(parse("_a 1\n").is_err());
    }

    #[test]
    fn numbers_drop_uncertainties() {
        assert_eq!(parse_number("0.1234(5)"), Some(0.1234));
        assert_eq!(parse_number("-.5"), Some(-0.5));
        assert_eq!(parse_number("1/4"), Some(0.25));
        assert_eq!(parse_number("12"), Some(12.0));
        assert_eq!(parse_number("x"), None);
    }

    #[test]
    fn save_frames_are_skipped() {
        let blocks = parse("data_d\nsave_frame\n_x 1\nsave_\n_y 2\n").unwrap();
        assert!(blocks[0].item("_x").is_none());
        assert_eq!(blocks[0].item("_y").unwrap().text, "2");
    }
}
