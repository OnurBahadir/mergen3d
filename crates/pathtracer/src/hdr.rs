//! Radiance HDR (RGBE) images: the header, then scanlines flat or in the
//! run-length encoding of newer files.

/// Width, height and linear RGB pixels from the top row, or what is wrong.
pub(crate) fn read(bytes: &[u8]) -> Result<(usize, usize, Vec<[f32; 3]>), &'static str> {
    let mut at = 0;
    let mut line = || -> Option<&[u8]> {
        let rest = bytes.get(at..)?;
        let end = rest.iter().position(|&b| b == b'\n')?;
        at += end + 1;
        Some(&rest[..end])
    };
    let first = line().ok_or("no header")?;
    if !first.starts_with(b"#?") {
        return Err("no #?RADIANCE line");
    }
    loop {
        let l = line().ok_or("the header does not end")?;
        if l.is_empty() {
            break;
        }
        if let Some(format) = l.strip_prefix(b"FORMAT=")
            && format.trim_ascii() != b"32-bit_rle_rgbe"
        {
            return Err("only 32-bit_rle_rgbe pixels are read");
        }
    }
    let size = line().ok_or("no image size")?;
    let size = std::str::from_utf8(size).map_err(|_| "unreadable image size")?;
    let words: Vec<&str> = size.split_whitespace().collect();
    let (height, width) = match words.as_slice() {
        ["-Y", h, "+X", w] => (h.parse::<usize>(), w.parse::<usize>()),
        _ => return Err("only images stored from the top left (-Y H +X W) are read"),
    };
    let (height, width) = (height.map_err(|_| "bad height")?, width.map_err(|_| "bad width")?);
    if width == 0 || height == 0 || width.saturating_mul(height) > 1 << 28 {
        return Err("bad image size");
    }

    let data = &bytes[at..];
    let mut pos = 0;
    let mut pixels = Vec::with_capacity(width * height);
    let mut scan = vec![[0u8; 4]; width];
    for _ in 0..height {
        let run_length = (8..0x8000).contains(&width)
            && data.get(pos..pos + 4).is_some_and(|h| {
                h[0] == 2
                    && h[1] == 2
                    && h[2] & 0x80 == 0
                    && usize::from(h[2]) << 8 | usize::from(h[3]) == width
            });
        if run_length {
            pos += 4;
            for channel in 0..4 {
                let mut x = 0;
                while x < width {
                    let &count = data.get(pos).ok_or("the pixels end early")?;
                    pos += 1;
                    if count > 128 {
                        let count = usize::from(count - 128);
                        let &value = data.get(pos).ok_or("the pixels end early")?;
                        pos += 1;
                        if x + count > width {
                            return Err("a run passes the end of its scanline");
                        }
                        scan[x..x + count].iter_mut().for_each(|p| p[channel] = value);
                        x += count;
                    } else {
                        let count = usize::from(count);
                        if count == 0 || x + count > width {
                            return Err("bad run in a scanline");
                        }
                        let values = data.get(pos..pos + count).ok_or("the pixels end early")?;
                        pos += count;
                        for (p, &value) in scan[x..x + count].iter_mut().zip(values) {
                            p[channel] = value;
                        }
                        x += count;
                    }
                }
            }
        } else {
            let flat = data.get(pos..pos + 4 * width).ok_or("the pixels end early")?;
            pos += 4 * width;
            for (p, rgbe) in scan.iter_mut().zip(flat.as_chunks::<4>().0) {
                *p = *rgbe;
            }
        }
        pixels.extend(scan.iter().map(|&p| decode(p)));
    }
    Ok((width, height, pixels))
}

/// A shared-exponent pixel as linear RGB.
fn decode([r, g, b, e]: [u8; 4]) -> [f32; 3] {
    if e == 0 {
        return [0.0; 3];
    }
    let scale = 2f32.powi(i32::from(e) - 136);
    [r, g, b].map(|c| (f32::from(c) + 0.5) * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(value: f32) -> [u8; 4] {
        // The exponent with the mantissa in [128, 256).
        let e = value.log2().floor() as i32 + 1;
        let m = (value / 2f32.powi(e - 8) - 0.5).round().clamp(0.0, 255.0) as u8;
        [m, m, m, (e + 128) as u8]
    }

    #[test]
    fn flat_and_run_length_scanlines_read() {
        let width = 10;
        let mut file = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\nEXPOSURE=1\n\n-Y 2 +X 10\n".to_vec();
        // Row 1 flat.
        for x in 0..width {
            file.extend(encode(1.0 + x as f32));
        }
        // Row 2 run-length: 10 pixels of 0.5 in each channel's run.
        let half = encode(0.5);
        file.extend([2, 2, 0, width as u8]);
        for value in half {
            file.extend([128 + width as u8, value]);
        }
        let (w, h, pixels) = read(&file).unwrap();
        assert_eq!((w, h), (10, 2));
        for (x, pixel) in pixels[..width].iter().enumerate() {
            let expected = 1.0 + x as f32;
            assert!((pixel[0] - expected).abs() / expected < 0.01, "{x}: {pixel:?}");
        }
        assert!(pixels[10..].iter().all(|p| (p[1] - 0.5).abs() < 0.01));
    }

    #[test]
    fn unusual_files_are_refused() {
        assert!(read(b"P6\n").is_err());
        assert!(read(b"#?RADIANCE\nFORMAT=32-bit_rle_xyze\n\n-Y 1 +X 1\n").is_err());
        assert!(read(b"#?RADIANCE\n\n+Y 1 +X 1\n\0\0\0\0").is_err());
        assert!(read(b"#?RADIANCE\n\n-Y 2 +X 1\n\x80\x80\x80\x81").is_err(), "ends early");
    }
}
