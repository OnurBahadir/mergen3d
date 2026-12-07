//! Space-group operations from symbols: Hall symbols, Hermann–Mauguin
//! symbols as CIF files write them, and ITA numbers.

use glam::DVec3;
use mergen3d_core::{DeclaredSymmetry, LatticeParameters, SymOp};
use moyo::data::{HallSymbol, HallSymbolEntry, Setting, hall_symbol_entry};

/// Number of Hall settings in the database.
const HALL_SETTINGS: i32 = 530;

/// All operations of a space group given by its Hall symbol (`-P 2ybc`),
/// lattice centerings included, in the conventional cell.
pub fn operations_for_hall(hall_symbol: &str) -> Option<Vec<SymOp>> {
    let symbol = HallSymbol::new(hall_symbol.trim().trim_matches(|c| c == '\'' || c == '"'))?;
    let centering = symbol.centering.lattice_points();
    let mut ops: Vec<SymOp> = Vec::new();
    for op in symbol.traverse() {
        for t in &centering {
            let mut rotation = [[0; 3]; 3];
            for (i, row) in rotation.iter_mut().enumerate() {
                for (j, value) in row.iter_mut().enumerate() {
                    *value = op.rotation[(i, j)];
                }
            }
            let translation =
                DVec3::new(op.translation.x + t.x, op.translation.y + t.y, op.translation.z + t.z);
            let candidate = SymOp { rotation, translation }.normalized();
            if !ops.iter().any(|o| o.equivalent(&candidate)) {
                ops.push(candidate);
            }
        }
    }
    Some(ops)
}

/// Operations of space group `number` (1–230) in the standard setting:
/// unique axis b, origin choice 2, hexagonal axes.
pub fn operations_for_number(number: u16) -> Option<Vec<SymOp>> {
    let entry = standard_entry(number)?;
    operations_for_hall(entry.hall_symbol)
}

/// Operations of the space group named by a Hermann–Mauguin symbol as found
/// in CIF files (`P 1 21/c 1`, `P21/n`, `Fd-3m:1`, `R -3 m :H`). When the
/// symbol leaves the rhombohedral axes open, `lattice` decides.
pub fn operations_for_hm(symbol: &str, lattice: Option<&LatticeParameters>) -> Option<Vec<SymOp>> {
    let entry = find_hm(symbol, lattice)?;
    operations_for_hall(entry.hall_symbol)
}

/// The database entry (Hall setting) a Hermann–Mauguin symbol stands for.
pub fn find_hm(symbol: &str, lattice: Option<&LatticeParameters>) -> Option<HallSymbolEntry> {
    let (main, suffix) = split_setting(symbol);
    let key = squash(&main);
    if key.is_empty() {
        return None;
    }
    let entries = || (1..=HALL_SETTINGS).filter_map(hall_symbol_entry);
    // From strictest to loosest spelling.
    let tiers: [&dyn Fn(&HallSymbolEntry) -> bool; 3] =
        [&|e| squash(e.hm_full) == key, &|e| squash(&drop_unit_axes(e.hm_full)) == key, &|e| {
            squash(e.hm_short) == key
        }];
    for matches in tiers {
        let candidates: Vec<HallSymbolEntry> = entries().filter(|e| matches(e)).collect();
        if let Some(entry) = pick(&candidates, suffix.as_deref(), lattice) {
            return Some(entry);
        }
    }
    None
}

/// The space group a number (`14`) or a Hermann–Mauguin symbol (`P 21/c`,
/// `Fd-3m:1`) names, with its operations: what setting a group on a
/// structure takes. A number picks the standard setting.
pub fn declared_symmetry(
    text: &str,
    lattice: Option<&LatticeParameters>,
) -> Option<DeclaredSymmetry> {
    let text = text.trim();
    let entry = match text.parse::<u16>() {
        Ok(number) => standard_entry(number)?,
        Err(_) => find_hm(text, lattice)?,
    };
    Some(DeclaredSymmetry {
        hm_symbol: Some(hm_name(&entry)),
        hall_symbol: Some(entry.hall_symbol.to_owned()),
        number: u16::try_from(entry.number).ok(),
        ops: operations_for_hall(entry.hall_symbol)?,
    })
}

/// How a setting is written: the short symbol, with its origin choice or
/// axes after a colon (`F d -3 m:2`, `R -3 m:H`), or the full symbol where
/// settings share a short one (`P 1 21/c 1`).
pub fn hm_name(entry: &HallSymbolEntry) -> String {
    let shared = || {
        (1..=HALL_SETTINGS)
            .filter_map(hall_symbol_entry)
            .filter(|e| e.hm_short == entry.hm_short)
            .nth(1)
            .is_some()
    };
    let name = if matches!(entry.setting, "1" | "2" | "H" | "R") {
        format!("{}:{}", entry.hm_short, entry.setting)
    } else if shared() {
        entry.hm_full.to_owned()
    } else {
        entry.hm_short.to_owned()
    };
    name.replace('_', "")
}

fn standard_entry(number: u16) -> Option<HallSymbolEntry> {
    if !(1..=230).contains(&number) {
        return None;
    }
    hall_symbol_entry(Setting::Standard.hall_number(i32::from(number))?)
}

/// Chooses among settings that share a symbol: the one the suffix names,
/// else the rhombohedral axes the lattice implies, else the standard one.
fn pick(
    candidates: &[HallSymbolEntry],
    suffix: Option<&str>,
    lattice: Option<&LatticeParameters>,
) -> Option<HallSymbolEntry> {
    let first = candidates.first()?;
    if let Some(suffix) = suffix {
        return candidates.iter().find(|e| e.setting.eq_ignore_ascii_case(suffix)).cloned();
    }
    let axes = lattice.map(|p| if (p.gamma - 120.0).abs() < 0.5 { "H" } else { "R" });
    if let Some(axes) = axes
        && let Some(entry) = candidates.iter().find(|e| e.setting == axes)
    {
        return Some(entry.clone());
    }
    let standard = Setting::Standard.hall_number(first.number);
    candidates
        .iter()
        .find(|e| Some(e.hall_number) == standard)
        .or_else(|| candidates.iter().min_by_key(|e| e.hall_number))
        .cloned()
}

/// Splits `Fd-3m:2` / `R -3 m :H` / `P 4/n Z` into the symbol and its
/// setting suffix (`1`, `2`, `H`, `R`).
fn split_setting(symbol: &str) -> (String, Option<String>) {
    let symbol = symbol.trim().trim_matches(|c| c == '\'' || c == '"').trim();
    if let Some((main, suffix)) = symbol.split_once(':') {
        let suffix = suffix.trim().to_ascii_uppercase();
        return (main.to_owned(), (!suffix.is_empty()).then_some(suffix));
    }
    // SHELX-style origin markers: S = origin choice 1, Z = origin choice 2.
    let mut words: Vec<&str> = symbol.split_whitespace().collect();
    let suffix = match words.last() {
        Some(&"S") => Some("1"),
        Some(&"Z") => Some("2"),
        _ => None,
    };
    if suffix.is_some() {
        words.pop();
    }
    (words.join(" "), suffix.map(str::to_owned))
}

/// Removes spaces and subscript underscores: `P 1 2_1/c 1` → `P121/c1`.
fn squash(symbol: &str) -> String {
    symbol.chars().filter(|c| !c.is_whitespace() && *c != '_').collect()
}

/// `P 1 2_1/n 1` → `P 2_1/n`: the short monoclinic spelling of a setting.
fn drop_unit_axes(full: &str) -> String {
    let words: Vec<&str> = full.split_whitespace().collect();
    if words.len() <= 2 {
        return full.to_owned();
    }
    let kept: Vec<&str> =
        words.iter().enumerate().filter(|&(i, w)| i == 0 || *w != "1").map(|(_, w)| *w).collect();
    kept.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(symbol: &str) -> Option<i32> {
        find_hm(symbol, None).map(|e| e.number)
    }

    #[test]
    fn group_orders_match_tables() {
        // |G| in the conventional cell, centering included.
        for (n, order) in [
            (1, 1),
            (2, 2),
            (14, 4),
            (62, 8),
            (139, 32),
            (166, 36),
            (194, 24),
            (221, 48),
            (225, 192),
            (227, 192),
            (230, 96),
        ] {
            assert_eq!(operations_for_number(n).unwrap().len(), order, "group {n}");
        }
        assert!(operations_for_number(0).is_none());
        assert!(operations_for_number(231).is_none());
    }

    #[test]
    fn numbers_and_symbols_name_groups() {
        let p21c = declared_symmetry("14", None).unwrap();
        assert_eq!(p21c.number, Some(14));
        assert_eq!(p21c.hm_symbol.as_deref(), Some("P 1 21/c 1"));
        assert_eq!(p21c.ops.len(), 4);
        let again = declared_symmetry(p21c.hm_symbol.as_deref().unwrap(), None).unwrap();
        assert_eq!(again.hall_symbol, p21c.hall_symbol);
        let diamond = declared_symmetry("Fd-3m:1", None).unwrap();
        assert_eq!(diamond.hm_symbol.as_deref(), Some("F d -3 m:1"));
        assert_eq!(diamond.ops.len(), 192);
        assert_eq!(
            declared_symmetry(" Pnma ", None).unwrap().hm_symbol.as_deref(),
            Some("P n m a")
        );
        assert_eq!(declared_symmetry("1", None).unwrap().hm_symbol.as_deref(), Some("P 1"));
        assert!(declared_symmetry("231", None).is_none());
        assert!(declared_symmetry("Q 9", None).is_none());
        assert!(declared_symmetry("", None).is_none());
    }

    #[test]
    fn hm_spellings_resolve() {
        assert_eq!(number("P 1 21/c 1"), Some(14));
        assert_eq!(number("P21/c"), Some(14));
        assert_eq!(number("P 21/n"), Some(14));
        assert_eq!(number("Pnma"), Some(62));
        assert_eq!(number("P n m a"), Some(62));
        assert_eq!(number("Fm-3m"), Some(225));
        assert_eq!(number("F m -3 m"), Some(225));
        assert_eq!(number("P 63/m m c"), Some(194));
        assert_eq!(number("'I 41/a m d'"), Some(141));
        assert_eq!(number("C 1 2/c 1"), Some(15));
        assert_eq!(number("Q 9"), None);
    }

    #[test]
    fn settings_follow_suffixes() {
        let origin1 = find_hm("F d -3 m :1", None).unwrap();
        let origin2 = find_hm("Fd-3m:2", None).unwrap();
        assert_eq!((origin1.number, origin2.number), (227, 227));
        assert_eq!((origin1.setting, origin2.setting), ("1", "2"));
        assert_eq!(find_hm("F d -3 m", None).unwrap().setting, "2", "standard is origin 2");
        assert_eq!(find_hm("F d -3 m S", None).unwrap().setting, "1");

        assert_eq!(find_hm("R -3 m :R", None).unwrap().setting, "R");
        assert_eq!(find_hm("R -3 m", None).unwrap().setting, "H");
        let rhombohedral =
            LatticeParameters { a: 5.0, b: 5.0, c: 5.0, alpha: 80.0, beta: 80.0, gamma: 80.0 };
        assert_eq!(find_hm("R -3 m", Some(&rhombohedral)).unwrap().setting, "R");
    }

    #[test]
    fn nonstandard_setting_keeps_its_glide() {
        // P 21/n moves the glide; its ops must differ from P 21/c.
        let c = operations_for_hm("P 1 21/c 1", None).unwrap();
        let n = operations_for_hm("P 1 21/n 1", None).unwrap();
        assert_eq!(c.len(), 4);
        assert_ne!(c, n);
        let glide = SymOp::parse("x+1/2,-y+1/2,z+1/2").unwrap();
        assert!(n.iter().any(|op| op.equivalent(&glide)));
    }

    #[test]
    fn hall_symbols_parse() {
        let ops = operations_for_hall("-P 2ybc").unwrap();
        assert_eq!(ops.len(), 4);
        assert!(ops.iter().any(SymOp::is_identity));
        assert!(operations_for_hall("nonsense").is_none());
    }
}
