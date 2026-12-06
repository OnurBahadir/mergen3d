//! Sets of drawn spheres (selected, hidden): one bit per sphere of the
//! display model, in the word layout the renderer takes.

use crate::ui::LabelMode;

/// Labels drawn at most; more would only cover each other.
pub const MAX_LABELS: usize = 20_000;

/// The spheres `mode` labels, at most [`MAX_LABELS`], and how many it would
/// label without that cap.
pub fn labelled(mode: LabelMode, selection: &SphereSet, hidden: &SphereSet) -> (Vec<u32>, usize) {
    match mode {
        LabelMode::Off => (Vec::new(), 0),
        LabelMode::Selected => {
            let shown = selection.iter().filter(|&i| !hidden.contains(i));
            (shown.take(MAX_LABELS).collect(), selection.count())
        }
        LabelMode::All => {
            let shown = (0..selection.capacity() as u32).filter(|&i| !hidden.contains(i));
            (shown.take(MAX_LABELS).collect(), selection.capacity() - hidden.count())
        }
    }
}

/// Whether `(x, y)` lies inside the polygon with corners `points`
/// (even–odd rule, so a lasso that crosses itself works as drawn).
pub fn inside_polygon(points: &[[f32; 2]], x: f32, y: f32) -> bool {
    let mut inside = false;
    let Some(&(mut previous)) = points.last() else { return false };
    for &[xi, yi] in points {
        let [xj, yj] = previous;
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        previous = [xi, yi];
    }
    inside
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SphereSet {
    words: Vec<u32>,
    /// Spheres the set can hold.
    len: usize,
    count: usize,
}

impl SphereSet {
    pub fn new(len: usize) -> Self {
        Self { words: vec![0; len.div_ceil(32)], len, count: 0 }
    }

    /// Spheres the set can hold (members are below this).
    pub fn capacity(&self) -> usize {
        self.len
    }

    /// Members.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn contains(&self, i: u32) -> bool {
        let i = i as usize;
        i < self.len && self.words[i / 32] & (1 << (i % 32)) != 0
    }

    /// Adds `i`; returns whether it was new.
    pub fn insert(&mut self, i: u32) -> bool {
        if (i as usize) >= self.len || self.contains(i) {
            return false;
        }
        self.words[i as usize / 32] |= 1 << (i % 32);
        self.count += 1;
        true
    }

    /// Removes `i`; returns whether it was a member.
    pub fn remove(&mut self, i: u32) -> bool {
        if !self.contains(i) {
            return false;
        }
        self.words[i as usize / 32] &= !(1 << (i % 32));
        self.count -= 1;
        true
    }

    pub fn toggle(&mut self, i: u32) {
        if !self.remove(i) {
            self.insert(i);
        }
    }

    pub fn clear(&mut self) {
        self.words.fill(0);
        self.count = 0;
    }

    /// Every sphere for which `keep` holds becomes a member; the others not.
    pub fn assign(&mut self, mut keep: impl FnMut(u32) -> bool) {
        self.clear();
        for i in 0..self.len as u32 {
            if keep(i) {
                self.insert(i);
            }
        }
    }

    /// Members in increasing order.
    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.words.iter().enumerate().flat_map(|(w, &word)| {
            let mut bits = word;
            std::iter::from_fn(move || {
                (bits != 0).then(|| {
                    let bit = bits.trailing_zeros();
                    bits &= bits - 1;
                    w as u32 * 32 + bit
                })
            })
        })
    }

    /// Bit `i % 32` of word `i / 32` is sphere `i`.
    pub fn words(&self) -> &[u32] {
        &self.words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lassos_hold_what_they_enclose() {
        // An L shape: the notch is outside.
        let l = [[0.0, 0.0], [4.0, 0.0], [4.0, 1.0], [1.0, 1.0], [1.0, 4.0], [0.0, 4.0]];
        assert!(inside_polygon(&l, 0.5, 3.0));
        assert!(inside_polygon(&l, 3.0, 0.5));
        assert!(!inside_polygon(&l, 3.0, 3.0));
        assert!(!inside_polygon(&l, -1.0, 0.5));
        assert!(!inside_polygon(&[], 0.0, 0.0));
    }

    #[test]
    fn members_are_counted_and_listed_in_order() {
        let mut set = SphereSet::new(70);
        assert!(set.is_empty());
        assert!(set.insert(69));
        assert!(set.insert(3));
        assert!(!set.insert(3));
        assert!(!set.insert(70), "beyond the capacity");
        set.toggle(31);
        set.toggle(32);
        set.toggle(32);
        assert_eq!(set.iter().collect::<Vec<_>>(), [3, 31, 69]);
        assert_eq!(set.count(), 3);
        assert_eq!(set.words(), [1 << 3 | 1 << 31, 0, 1 << 5]);
        assert!(set.remove(31) && !set.remove(31));
        set.assign(|i| i % 10 == 0);
        assert_eq!(set.iter().collect::<Vec<_>>(), [0, 10, 20, 30, 40, 50, 60]);
        set.clear();
        assert!(set.is_empty() && set.iter().next().is_none());
    }

    #[test]
    fn labels_skip_hidden_spheres_and_stop_at_the_cap() {
        let mut selection = SphereSet::new(MAX_LABELS + 10);
        let mut hidden = SphereSet::new(MAX_LABELS + 10);
        selection.insert(4);
        selection.insert(7);
        hidden.insert(7);
        hidden.insert(0);
        assert_eq!(labelled(LabelMode::Off, &selection, &hidden), (vec![], 0));
        assert_eq!(labelled(LabelMode::Selected, &selection, &hidden), (vec![4], 2));
        let (all, total) = labelled(LabelMode::All, &selection, &hidden);
        assert_eq!((all.len(), all[0], total), (MAX_LABELS, 1, MAX_LABELS + 8));
    }
}
