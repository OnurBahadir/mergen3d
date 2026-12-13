// The program's icon: the MERGEN3D mark of the toolbar (a square with
// crosshair ticks and a center dot) on a dark tile with rounded corners.
//
// Drawn by code so that no image file is kept. The build script includes
// this file to write the exe's `.ico`; the program uses it for the window
// and taskbar icons. Keep it free of `use crate::…`.

/// The tile, the app's chrome color.
const ICON_TILE: [f32; 3] = [15.0, 18.0, 21.0];
/// The mark, the app's accent.
const ICON_MARK: [f32; 3] = [63.0, 208.0, 201.0];
/// Corner radius of the tile, as a share of the side.
const ICON_CORNER: f32 = 0.18;
/// The margin around the mark, as a share of the side.
const ICON_MARGIN: f32 = 0.14;
/// Samples per pixel along each side.
const ICON_SAMPLES: u32 = 8;

/// The mark in pixels, measured from the icon's center: edges fall on
/// pixel edges, so the lines stay sharp at 16 px.
struct IconMark {
    /// Half the side of the square the mark fills.
    half: f32,
    /// The square's line, from its inner to its outer half side.
    square: (f32, f32),
    /// Half the width of a tick; ticks run from `tick_end` out to `half`.
    tick: f32,
    tick_end: f32,
    /// The dot's radius; below 40 px of mark half the side of a square on
    /// whole pixels, which a few pixels show better than a circle.
    dot: f32,
    round_dot: bool,
}

impl IconMark {
    fn new(size: u32) -> Self {
        let side = size as f32;
        let margin = (ICON_MARGIN * side).round();
        let region = side - 2.0 * margin;
        // The toolbar's lines (1.4 px at 18 px) rounded to whole pixels of
        // the side's parity, so that the ticks sit on pixel edges too.
        let line = 0.078 * region;
        let width = if size.is_multiple_of(2) {
            ((line / 2.0).round() * 2.0).max(2.0)
        } else {
            (((line - 1.0) / 2.0).round() * 2.0 + 1.0).max(1.0)
        };
        let outer = (margin + 0.125 * region - width / 2.0).round();
        Self {
            half: side / 2.0 - margin,
            square: (side / 2.0 - outer - width, side / 2.0 - outer),
            tick: width / 2.0,
            tick_end: side / 2.0 - margin - (0.3 * region).round(),
            dot: if region >= 40.0 {
                (0.08 * region).max(width / 2.0)
            } else if size.is_multiple_of(2) {
                (0.08 * region).round().max(width / 2.0)
            } else {
                ((0.08 * region - 0.5).round() + 0.5).max(width / 2.0)
            },
            round_dot: region >= 40.0,
        }
    }

    /// Whether (`x`, `y`), in pixels from the center, is on the mark.
    fn at(&self, x: f32, y: f32) -> bool {
        let (ax, ay) = (x.abs(), y.abs());
        if ax > self.half || ay > self.half {
            return false;
        }
        let square = (self.square.0..=self.square.1).contains(&ax.max(ay));
        let tick = |along: f32, across: f32| across <= self.tick && along >= self.tick_end;
        let dot = if self.round_dot {
            x * x + y * y <= self.dot * self.dot
        } else {
            ax.max(ay) <= self.dot
        };
        square || tick(ay, ax) || tick(ax, ay) || dot
    }
}

/// The icon `size` pixels square: RGBA, 8 bits a channel, not
/// premultiplied, rows from the top.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let side = size as f32;
    let mark = IconMark::new(size);
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    let total = (ICON_SAMPLES * ICON_SAMPLES) as f32;
    let step = 1.0 / ICON_SAMPLES as f32;
    for row in 0..size {
        for column in 0..size {
            let mut color = [0.0f32; 3];
            let mut covered = 0.0f32;
            for sy in 0..ICON_SAMPLES {
                for sx in 0..ICON_SAMPLES {
                    let x = column as f32 + (sx as f32 + 0.5) * step - side / 2.0;
                    let y = row as f32 + (sy as f32 + 0.5) * step - side / 2.0;
                    let paint = if mark.at(x, y) {
                        ICON_MARK
                    } else if icon_tile_at(x / side, y / side) {
                        ICON_TILE
                    } else {
                        continue;
                    };
                    for (c, p) in color.iter_mut().zip(paint) {
                        *c += p;
                    }
                    covered += 1.0;
                }
            }
            if covered == 0.0 {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                for c in color {
                    pixels.push((c / covered).round() as u8);
                }
                pixels.push((255.0 * covered / total).round() as u8);
            }
        }
    }
    pixels
}

/// Whether (`x`, `y`), in sides from the center, is on the tile.
fn icon_tile_at(x: f32, y: f32) -> bool {
    let inner = 0.5 - ICON_CORNER;
    let dx = (x.abs() - inner).max(0.0);
    let dy = (y.abs() - inner).max(0.0);
    dx * dx + dy * dy <= ICON_CORNER * ICON_CORNER
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pixels: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    #[test]
    fn the_icon_is_symmetric_with_clear_corners_and_the_mark_in_the_middle() {
        for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
            let pixels = icon_rgba(size);
            assert_eq!(pixels.len(), (size * size * 4) as usize);
            assert!(pixel(&pixels, size, 0, 0)[3] < 16, "{size}: the corner is (nearly) clear");
            let center = pixel(&pixels, size, size / 2, size / 2);
            assert_eq!(center, [63, 208, 201, 255], "{size}: the dot");
            let edge = pixel(&pixels, size, 1, size / 2 - size / 4);
            assert_eq!(edge, [15, 18, 21, 255], "{size}: the tile");
            for y in 0..size {
                for x in 0..size {
                    let here = pixel(&pixels, size, x, y);
                    assert_eq!(here, pixel(&pixels, size, size - 1 - x, y), "{size}: ({x}, {y})");
                    assert_eq!(here, pixel(&pixels, size, x, size - 1 - y), "{size}: ({x}, {y})");
                    assert_eq!(here, pixel(&pixels, size, y, x), "{size}: ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn small_icons_have_sharp_lines() {
        // Inside the tile every pixel is the tile or the mark, not a blend.
        for size in [16, 20, 24, 32, 48] {
            let pixels = icon_rgba(size);
            for y in 0..size {
                for x in 0..size {
                    let [r, g, b, a] = pixel(&pixels, size, x, y);
                    if a == 255 {
                        assert!(
                            [r, g, b] == [15, 18, 21] || [r, g, b] == [63, 208, 201],
                            "{size}: ({x}, {y}) is {r}, {g}, {b}"
                        );
                    }
                }
            }
        }
    }
}
