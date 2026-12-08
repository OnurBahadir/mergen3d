//! Measured powder patterns from text files: xy (2θ, intensity), xye (with
//! σ) and csv. Comment lines (`#`, `!`, `;`, `%`, `*`, `//`) and header
//! lines that are not numbers are skipped; columns are split by whitespace,
//! commas or semicolons (with decimal commas when semicolons separate).

/// A measured pattern, by increasing 2θ.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measured {
    /// 2θ in degrees.
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// Standard uncertainties, if the file has a third column.
    pub sigma: Option<Vec<f64>>,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MeasuredError {
    #[error("no data: expected rows of 2θ and intensity (and σ)")]
    Empty,
    #[error("line {line}: {message}")]
    Line { line: usize, message: String },
}

impl Measured {
    pub fn len(&self) -> usize {
        self.x.len()
    }

    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }

    /// Reads an xy, xye or csv file's text.
    pub fn parse(text: &str) -> Result<Measured, MeasuredError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut rows: Vec<(f64, f64, Option<f64>)> = Vec::new();
        let mut columns = 0;
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            let comment = ["#", "!", ";", "%", "*", "//"].iter().any(|c| line.starts_with(c));
            if line.is_empty() || comment {
                continue;
            }
            let fields: Vec<String> = if line.contains(';') {
                line.split(';').map(|f| f.trim().replace(',', ".")).collect()
            } else if line.contains(',') {
                line.split(',').map(|f| f.trim().to_owned()).collect()
            } else {
                line.split_whitespace().map(str::to_owned).collect()
            };
            let values: Vec<Option<f64>> =
                fields.iter().filter(|f| !f.is_empty()).map(|f| f.parse::<f64>().ok()).collect();
            let numbers: Vec<f64> = values.iter().map_while(|v| *v).collect();
            if numbers.len() < 2 {
                // Headers before the data and text after it are skipped.
                continue;
            }
            if columns == 0 {
                columns = numbers.len().min(3);
            }
            let line = number + 1;
            if numbers.len() < columns {
                return Err(MeasuredError::Line {
                    line,
                    message: format!("expected {columns} numbers, found {}", numbers.len()),
                });
            }
            if numbers[..columns].iter().any(|v| !v.is_finite()) {
                return Err(MeasuredError::Line { line, message: "not a finite number".into() });
            }
            rows.push((numbers[0], numbers[1], (columns == 3).then(|| numbers[2])));
        }
        if rows.is_empty() {
            return Err(MeasuredError::Empty);
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let sigma = (columns == 3).then(|| rows.iter().map(|r| r.2.unwrap_or(0.0)).collect());
        Ok(Measured {
            x: rows.iter().map(|r| r.0).collect(),
            y: rows.iter().map(|r| r.1).collect(),
            sigma,
        })
    }

    /// Intensities scaled so that the range min..max becomes 0..100.
    pub fn normalized(&self) -> Vec<f64> {
        let lo = self.y.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = self.y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let span = hi - lo;
        if span > 0.0 {
            self.y.iter().map(|y| (y - lo) / span * 100.0).collect()
        } else {
            vec![0.0; self.y.len()]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xy_files_with_headers_and_comments() {
        let text = "# Si, Cu Ka\n2theta counts\n10.0 5\n10.02 7\n\n10.04 6 # tail\nEND\n";
        let m = Measured::parse(text).unwrap();
        assert_eq!(m.x, [10.0, 10.02, 10.04]);
        assert_eq!(m.y, [5.0, 7.0, 6.0]);
        assert_eq!(m.sigma, None);
    }

    #[test]
    fn xye_files_keep_sigma_and_come_out_sorted() {
        let m = Measured::parse("20 4 2\n10 1 1\n15 9 3\n").unwrap();
        assert_eq!(m.x, [10.0, 15.0, 20.0]);
        assert_eq!(m.sigma, Some(vec![1.0, 3.0, 2.0]));
        assert_eq!(m.normalized(), [0.0, 100.0, 37.5]);
    }

    #[test]
    fn csv_with_commas_or_semicolons_and_decimal_commas() {
        let comma = Measured::parse("2theta,I\n10.5,3\n11.5,4\n").unwrap();
        assert_eq!(comma.x, [10.5, 11.5]);
        let semicolon = Measured::parse("\u{feff}x;y\n10,5;3\n11,5;4,25\n").unwrap();
        assert_eq!(semicolon.x, [10.5, 11.5]);
        assert_eq!(semicolon.y, [3.0, 4.25]);
    }

    #[test]
    fn short_rows_and_empty_files_are_reported() {
        assert_eq!(Measured::parse("# nothing\n"), Err(MeasuredError::Empty));
        let error = Measured::parse("1 2 3\n4 5\n").unwrap_err();
        // A two-number row after three-number rows is short.
        assert!(matches!(error, MeasuredError::Line { line: 2, .. }), "{error:?}");
    }
}
