//! Transparent compression: gzip, xz, bzip2 and zstd, recognized by their
//! magic bytes on reading and by the file extension on writing.

use std::io::{self, Read, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    None,
    Gzip,
    Xz,
    Bzip2,
    Zstd,
}

impl Compression {
    /// Recognizes a compressed stream by its first bytes.
    pub fn sniff(bytes: &[u8]) -> Self {
        match bytes {
            [0x1F, 0x8B, ..] => Self::Gzip,
            [0xFD, b'7', b'z', b'X', b'Z', 0x00, ..] => Self::Xz,
            [b'B', b'Z', b'h', ..] => Self::Bzip2,
            [0x28, 0xB5, 0x2F, 0xFD, ..] => Self::Zstd,
            _ => Self::None,
        }
    }

    /// From the last extension: `.gz`, `.xz`, `.bz2`, `.zst`.
    pub fn from_path(path: &Path) -> Self {
        let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("gz" | "gzip") => Self::Gzip,
            Some("xz") => Self::Xz,
            Some("bz2" | "bzip2") => Self::Bzip2,
            Some("zst" | "zstd") => Self::Zstd,
            _ => Self::None,
        }
    }

    pub fn extension(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Gzip => Some("gz"),
            Self::Xz => Some("xz"),
            Self::Bzip2 => Some("bz2"),
            Self::Zstd => Some("zst"),
        }
    }
}

/// Decompresses `bytes` if they start with a known magic number.
pub fn decompress(bytes: Vec<u8>) -> io::Result<(Vec<u8>, Compression)> {
    let kind = Compression::sniff(&bytes);
    let mut out = Vec::with_capacity(bytes.len() * 4);
    match kind {
        Compression::None => return Ok((bytes, kind)),
        Compression::Gzip => {
            flate2::read::MultiGzDecoder::new(&bytes[..]).read_to_end(&mut out)?;
        }
        Compression::Xz => {
            lzma_rust2::XzReader::new(&bytes[..], true).read_to_end(&mut out)?;
        }
        Compression::Bzip2 => {
            bzip2::read::MultiBzDecoder::new(&bytes[..]).read_to_end(&mut out)?;
        }
        Compression::Zstd => {
            // A .zst file may hold several frames back to back.
            let mut rest = &bytes[..];
            while !rest.is_empty() {
                let mut decoder = ruzstd::decoding::StreamingDecoder::new(&mut rest)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                decoder.read_to_end(&mut out)?;
            }
        }
    }
    Ok((out, kind))
}

/// The first `length` bytes `bytes` decompress to, or fewer if there are not
/// as many; damage further on goes unnoticed.
pub fn decompress_head(bytes: &[u8], length: usize) -> io::Result<Vec<u8>> {
    let invalid = |e: String| io::Error::new(io::ErrorKind::InvalidData, e);
    let mut out = Vec::with_capacity(length);
    let length = length as u64;
    match Compression::sniff(bytes) {
        Compression::None => bytes.take(length).read_to_end(&mut out)?,
        Compression::Gzip => {
            flate2::read::MultiGzDecoder::new(bytes).take(length).read_to_end(&mut out)?
        }
        Compression::Xz => {
            lzma_rust2::XzReader::new(bytes, true).take(length).read_to_end(&mut out)?
        }
        Compression::Bzip2 => {
            bzip2::read::MultiBzDecoder::new(bytes).take(length).read_to_end(&mut out)?
        }
        Compression::Zstd => ruzstd::decoding::StreamingDecoder::new(bytes)
            .map_err(|e| invalid(e.to_string()))?
            .take(length)
            .read_to_end(&mut out)?,
    };
    Ok(out)
}

/// Compresses `bytes` with `kind`.
pub fn compress(bytes: &[u8], kind: Compression) -> io::Result<Vec<u8>> {
    Ok(match kind {
        Compression::None => bytes.to_vec(),
        Compression::Gzip => {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(bytes)?;
            encoder.finish()?
        }
        Compression::Xz => {
            let options = lzma_rust2::XzOptions::with_preset(6);
            let mut encoder = lzma_rust2::XzWriter::new(Vec::new(), options)?;
            encoder.write_all(bytes)?;
            encoder.finish()?
        }
        Compression::Bzip2 => {
            let mut encoder =
                bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
            encoder.write_all(bytes)?;
            encoder.finish()?
        }
        Compression::Zstd => {
            ruzstd::encoding::compress_to_vec(bytes, ruzstd::encoding::CompressionLevel::Fastest)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_codec_round_trips() {
        let text = b"data_test\n_cell_length_a 3.905\n".repeat(50);
        for kind in [
            Compression::None,
            Compression::Gzip,
            Compression::Xz,
            Compression::Bzip2,
            Compression::Zstd,
        ] {
            let packed = compress(&text, kind).unwrap();
            assert_eq!(Compression::sniff(&packed), kind, "{kind:?}");
            let (unpacked, found) = decompress(packed).unwrap();
            assert_eq!(found, kind);
            assert_eq!(unpacked, text, "{kind:?}");
        }
    }

    #[test]
    fn extensions_map_to_codecs() {
        assert_eq!(Compression::from_path(Path::new("a.cif.gz")), Compression::Gzip);
        assert_eq!(Compression::from_path(Path::new("POSCAR.XZ")), Compression::Xz);
        assert_eq!(Compression::from_path(Path::new("a.cif")), Compression::None);
    }
}
