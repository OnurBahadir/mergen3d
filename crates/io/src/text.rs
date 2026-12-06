//! Helpers shared by the line-based readers and writers.

use std::collections::HashMap;
use std::ops::Range;

use mergen3d_core::{Element, Site, Structure};

use crate::ReadError;

/// Lines with their 1-based numbers, for error messages.
pub struct Lines<'a> {
    iter: std::iter::Peekable<std::str::Lines<'a>>,
    number: usize,
}

impl<'a> Lines<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { iter: text.lines().peekable(), number: 0 }
    }

    pub fn peek(&mut self) -> Option<&'a str> {
        self.iter.peek().copied()
    }

    pub fn next_line(&mut self) -> Option<&'a str> {
        let line = self.iter.next()?;
        self.number += 1;
        Some(line)
    }

    /// The next line, or an error naming what was expected there.
    pub fn expect(&mut self, what: &str) -> Result<&'a str, ReadError> {
        self.next_line().ok_or_else(|| {
            ReadError::at(self.number + 1, format!("the file ends where {what} should be"))
        })
    }

    /// An error at the line last returned.
    pub fn error(&self, message: impl Into<String>) -> ReadError {
        ReadError::at(self.number.max(1), message)
    }
}

/// A fixed-column field (0-based, end exclusive), trimmed; empty when the
/// line is too short.
pub fn field(line: &str, columns: Range<usize>) -> &str {
    let end = columns.end.min(line.len());
    let start = columns.start.min(end);
    line.get(start..end).unwrap_or("").trim()
}

/// A real number, also in Fortran's `1.0D-3` notation.
pub fn real(text: &str) -> Option<f64> {
    text.parse().ok().or_else(|| {
        let fixed: String =
            text.chars().map(|c| if matches!(c, 'D' | 'd') { 'e' } else { c }).collect();
        fixed.parse().ok()
    })
}

/// `T`, `True`, `1` → true; `F`, `False`, `0` → false (any case).
pub fn logical(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "t" | "true" | "1" | ".true." => Some(true),
        "f" | "false" | "0" | ".false." => Some(false),
        _ => None,
    }
}

/// Remembers symbol → element lookups, since large files repeat a handful
/// of symbols millions of times.
#[derive(Default)]
pub struct SpeciesCache {
    last: Option<(String, Option<Element>)>,
    map: HashMap<String, Option<Element>>,
}

impl SpeciesCache {
    pub fn get(&mut self, text: &str, lookup: impl Fn(&str) -> Option<Element>) -> Option<Element> {
        if let Some((last, element)) = &self.last
            && last == text
        {
            return *element;
        }
        let element = match self.map.get(text) {
            Some(&element) => element,
            None => {
                let element = lookup(text);
                self.map.insert(text.to_owned(), element);
                element
            }
        };
        self.last = Some((text.to_owned(), element));
        element
    }
}

/// An element symbol or atomic number, as XYZ files write either.
pub fn symbol_or_number(text: &str) -> Option<Element> {
    Element::from_symbol(text).or_else(|| text.parse::<u8>().ok().and_then(Element::new))
}

/// One site per element and occupancy, labelled with the symbol: how
/// formats without site labels group their atoms.
#[derive(Default)]
pub struct ElementSites {
    map: HashMap<(Element, u64), u32>,
}

impl ElementSites {
    pub fn get(&mut self, structure: &mut Structure, element: Element, occupancy: f64) -> u32 {
        *self.map.entry((element, occupancy.to_bits())).or_insert_with(|| {
            structure.add_site(Site::new(element.symbol(), element).with_occupancy(occupancy))
        })
    }
}

/// The text a single-line field may hold: line breaks become spaces.
pub fn one_line(text: &str) -> String {
    text.split(['\r', '\n']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_tolerate_short_lines() {
        assert_eq!(field("ATOM      1  N", 12..16), "N");
        assert_eq!(field("ATOM", 30..38), "");
        assert_eq!(field("ATOM  ü", 6..7), "");
    }

    #[test]
    fn fortran_exponents_parse() {
        assert_eq!(real("1.5D-1"), Some(0.15));
        assert_eq!(real("-2e3"), Some(-2000.0));
        assert_eq!(real("x"), None);
    }

    #[test]
    fn species_lookups_are_cached() {
        let mut cache = SpeciesCache::default();
        assert_eq!(cache.get("8", symbol_or_number), Some(Element::O));
        assert_eq!(cache.get("C", symbol_or_number), Some(Element::C));
        assert_eq!(cache.get("Qq", symbol_or_number), None);
        assert_eq!(cache.get("C", |_| None), Some(Element::C), "served from the cache");
    }
}
