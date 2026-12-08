//! Tick positions and labels, shared by the plots and the 2D map.

/// A step of 1, 2 or 5 times a power of ten giving about `count` ticks
/// over `span`.
pub fn nice_step(span: f64, count: f64) -> f64 {
    let raw = (span / count.max(1.0)).max(1e-12);
    let power = 10f64.powf(raw.log10().floor());
    let mantissa = raw / power;
    let nice = if mantissa < 1.5 {
        1.0
    } else if mantissa < 3.5 {
        2.0
    } else if mantissa < 7.5 {
        5.0
    } else {
        10.0
    };
    nice * power
}

/// A tick's value with as many decimals as its step has (one for 0.2), so
/// that 3 × 0.2 reads 0.6 and not 0.6000000000000001.
pub fn tick_text(value: f64, step: f64) -> String {
    let decimals = (-step.log10().floor()).clamp(0.0, 12.0) as usize;
    // Adding 0 turns −0 into 0.
    let value = (value / step).round() * step + 0.0;
    format!("{value:.decimals$}")
}

/// Ticks over `range` at a nice step giving about `count` of them, with
/// their labels.
pub fn ticks(range: [f64; 2], count: f64) -> Vec<(f64, String)> {
    let [lo, hi] = range;
    if !(lo.is_finite() && hi.is_finite() && hi > lo) {
        return Vec::new();
    }
    let step = nice_step(hi - lo, count);
    let mut out = Vec::new();
    let mut value = (lo / step).ceil() * step;
    while value <= hi + 1e-9 * step && out.len() < 200 {
        out.push((value, tick_text(value, step)));
        value += step;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_have_the_decimals_of_their_step() {
        let texts: Vec<String> = (0..6).map(|i| tick_text(f64::from(i) * 0.2, 0.2)).collect();
        assert_eq!(texts, ["0.0", "0.2", "0.4", "0.6", "0.8", "1.0"]);
        assert_eq!(tick_text(2.4000000000000004, 0.2), "2.4");
        assert_eq!(tick_text(15.0, 5.0), "15");
        assert_eq!(tick_text(0.15, 0.05), "0.15");
        assert_eq!(tick_text(-0.0, 0.5), "0.0");
    }

    #[test]
    fn steps_are_round() {
        assert_eq!(nice_step(10.0, 5.0), 2.0);
        assert_eq!(nice_step(7.8, 4.0), 2.0);
        assert_eq!(nice_step(0.03, 3.0), 0.01);
        assert_eq!(nice_step(100.0, 2.0), 50.0);
    }

    #[test]
    fn ticks_fall_on_round_numbers() {
        let t = ticks([5.0, 90.0], 8.0);
        let labels: Vec<&str> = t.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(labels, ["10", "20", "30", "40", "50", "60", "70", "80", "90"]);
        let t = ticks([0.0, 0.7], 4.0);
        assert_eq!(
            t.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>(),
            ["0.0", "0.2", "0.4", "0.6"]
        );
        assert!(ticks([1.0, 1.0], 5.0).is_empty());
    }
}
