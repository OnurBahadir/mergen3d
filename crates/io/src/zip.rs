//! ZIP archives, as MERGEN3D project files (`.mergen`) are: entries stored
//! or deflated, UTF-8 names, no encryption. Sizes, offsets and entry
//! counts past the classic limits (4 GiB, 65 535 entries) use ZIP64.
//! Archives made by other tools read too, within those limits.

use std::io::{Read as _, Write as _};

/// One file of an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum ZipError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("not a ZIP archive")]
    NotZip,
    #[error("the archive is damaged: {0}")]
    Damaged(String),
    #[error("`{name}` is {what}, which is not read")]
    Unsupported { name: String, what: &'static str },
    #[error("too large for a ZIP archive: {0}")]
    TooLarge(String),
}

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END64: u32 = 0x0606_4b50;
const LOCATOR64: u32 = 0x0706_4b50;
/// The extra field holding ZIP64 sizes and offsets.
const EXTRA64: u16 = 0x0001;
/// Version 2.0: deflate.
const VERSION: u16 = 20;
/// Version 4.5: ZIP64.
const VERSION64: u16 = 45;
/// Names are UTF-8.
const UTF8_NAMES: u16 = 1 << 11;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
/// A 32-bit field that says "see the ZIP64 record".
const MARK32: u32 = u32::MAX;
const MARK16: u16 = u16::MAX;

/// Where ZIP64 starts: values from `bytes` on, and `entries` or more files.
#[derive(Clone, Copy)]
struct Limits {
    bytes: u64,
    entries: usize,
}

const LIMITS: Limits = Limits { bytes: MARK32 as u64, entries: MARK16 as usize };

/// Writes `entries` (name, contents) as a ZIP archive, deflating those that
/// shrink, stamped with `time` (UTC seconds since 1970; earlier than 1980
/// is written as 1980). Entries, offsets or counts too large for the
/// classic fields are written with ZIP64.
pub fn write(entries: &[(&str, &[u8])], time: u64) -> Result<Vec<u8>, ZipError> {
    write_within(entries, time, LIMITS)
}

fn write_within(entries: &[(&str, &[u8])], time: u64, limits: Limits) -> Result<Vec<u8>, ZipError> {
    let (dos_time, dos_date) = dos_time(time);
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let name_len = u16::try_from(name.len())
            .map_err(|_| ZipError::TooLarge(format!("the name of `{name}`")))?;
        let crc = crc32fast::hash(data);
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data)?;
        let deflated = encoder.finish()?;
        let (method, stored) =
            if deflated.len() < data.len() { (DEFLATED, &deflated[..]) } else { (STORED, data) };
        let size = data.len() as u64;
        let compressed = stored.len() as u64;
        let offset = out.len() as u64;
        let big = |v: u64| v >= limits.bytes;
        let large_sizes = big(size) || big(compressed);
        let version = if large_sizes || big(offset) { VERSION64 } else { VERSION };

        // The local header: with ZIP64 it holds both sizes.
        put32(&mut out, LOCAL);
        for v in [version, UTF8_NAMES, method, dos_time, dos_date] {
            put16(&mut out, v);
        }
        put32(&mut out, crc);
        let (local_compressed, local_size) =
            if large_sizes { (MARK32, MARK32) } else { (compressed as u32, size as u32) };
        put32(&mut out, local_compressed);
        put32(&mut out, local_size);
        put16(&mut out, name_len);
        put16(&mut out, if large_sizes { 20 } else { 0 });
        out.extend_from_slice(name.as_bytes());
        if large_sizes {
            put16(&mut out, EXTRA64);
            put16(&mut out, 16);
            put64(&mut out, size);
            put64(&mut out, compressed);
        }
        out.extend_from_slice(stored);

        // The directory entry: ZIP64 holds only the fields that overflow,
        // in the order size, compressed size, offset.
        let mut extra = Vec::new();
        let (central_size, central_compressed, central_offset) = (
            if big(size) { MARK32 } else { size as u32 },
            if big(compressed) { MARK32 } else { compressed as u32 },
            if big(offset) { MARK32 } else { offset as u32 },
        );
        for (field, value) in
            [(central_size, size), (central_compressed, compressed), (central_offset, offset)]
        {
            if field == MARK32 {
                put64(&mut extra, value);
            }
        }
        put32(&mut central, CENTRAL);
        for v in [version, version, UTF8_NAMES, method, dos_time, dos_date] {
            put16(&mut central, v);
        }
        for v in [crc, central_compressed, central_size] {
            put32(&mut central, v);
        }
        let extra_len = if extra.is_empty() { 0 } else { 4 + extra.len() as u16 };
        // Name, extra field, comment, disk, internal attributes.
        for v in [name_len, extra_len, 0, 0, 0] {
            put16(&mut central, v);
        }
        put32(&mut central, 0);
        put32(&mut central, central_offset);
        central.extend_from_slice(name.as_bytes());
        if !extra.is_empty() {
            put16(&mut central, EXTRA64);
            put16(&mut central, extra.len() as u16);
            central.extend_from_slice(&extra);
        }
    }
    let start = out.len() as u64;
    let length = central.len() as u64;
    let count = entries.len();
    out.extend_from_slice(&central);
    let zip64 = start >= limits.bytes || length >= limits.bytes || count >= limits.entries;
    if zip64 {
        let record = out.len() as u64;
        put32(&mut out, END64);
        // The size of the rest of the record.
        put64(&mut out, 44);
        for v in [VERSION64, VERSION64] {
            put16(&mut out, v);
        }
        // This disk, the disk of the directory.
        put32(&mut out, 0);
        put32(&mut out, 0);
        for v in [count as u64, count as u64, length, start] {
            put64(&mut out, v);
        }
        put32(&mut out, LOCATOR64);
        put32(&mut out, 0);
        put64(&mut out, record);
        put32(&mut out, 1);
    }
    let count16 = if zip64 { MARK16 } else { count as u16 };
    put32(&mut out, END);
    for v in [0, 0, count16, count16] {
        put16(&mut out, v);
    }
    put32(&mut out, if zip64 { MARK32 } else { length as u32 });
    put32(&mut out, if zip64 { MARK32 } else { start as u32 });
    put16(&mut out, 0);
    Ok(out)
}

/// Reads every file of a ZIP archive (directories are skipped), checking
/// sizes and checksums.
pub fn read(bytes: &[u8]) -> Result<Vec<Entry>, ZipError> {
    let end = find_end(bytes).ok_or(ZipError::NotZip)?;
    let mut count = u64::from(get16(bytes, end + 10)?);
    let mut length = u64::from(get32(bytes, end + 12)?);
    let mut start = u64::from(get32(bytes, end + 16)?);
    if count == u64::from(MARK16) || length == u64::from(MARK32) || start == u64::from(MARK32) {
        // The ZIP64 record, found through the locator just before the end.
        if let Some(locator) =
            end.checked_sub(20).filter(|&at| get32(bytes, at).ok() == Some(LOCATOR64))
        {
            let record = to_usize(get64(bytes, locator + 8)?)?;
            if get32(bytes, record)? != END64 {
                return Err(ZipError::Damaged("the ZIP64 record is missing".into()));
            }
            count = get64(bytes, record + 32)?;
            length = get64(bytes, record + 40)?;
            start = get64(bytes, record + 48)?;
        }
    }
    let (start, length) = (to_usize(start)?, to_usize(length)?);
    let directory = start
        .checked_add(length)
        .and_then(|stop| bytes.get(start..stop))
        .ok_or_else(|| ZipError::Damaged("the directory lies outside the file".into()))?;
    // Each directory entry takes at least 46 bytes.
    let count = to_usize(count)?.min(directory.len() / 46);
    let mut entries = Vec::with_capacity(count);
    let mut at = 0;
    for _ in 0..count {
        if get32(directory, at)? != CENTRAL {
            return Err(ZipError::Damaged("a directory entry is missing".into()));
        }
        let flags = get16(directory, at + 8)?;
        let method = get16(directory, at + 10)?;
        let crc = get32(directory, at + 16)?;
        let mut compressed = u64::from(get32(directory, at + 20)?);
        let mut size = u64::from(get32(directory, at + 24)?);
        let name_len = usize::from(get16(directory, at + 28)?);
        let extra_len = usize::from(get16(directory, at + 30)?);
        let comment_len = usize::from(get16(directory, at + 32)?);
        let mut offset = u64::from(get32(directory, at + 42)?);
        let name = directory
            .get(at + 46..at + 46 + name_len)
            .ok_or_else(|| ZipError::Damaged("a name runs past the directory".into()))?;
        let extra = directory
            .get(at + 46 + name_len..at + 46 + name_len + extra_len)
            .ok_or_else(|| ZipError::Damaged("an extra field runs past the directory".into()))?;
        // ZIP64 values, in order, for the fields that are marked.
        if let Some(mut values) = zip64_values(extra) {
            for field in [&mut size, &mut compressed, &mut offset] {
                if *field == u64::from(MARK32) {
                    *field = values
                        .next()
                        .ok_or_else(|| ZipError::Damaged("a ZIP64 field is missing".into()))?;
                }
            }
        }
        let name = String::from_utf8_lossy(name).into_owned();
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') {
            continue;
        }
        let unsupported = |what| ZipError::Unsupported { name: name.clone(), what };
        if flags & 1 != 0 {
            return Err(unsupported("encrypted"));
        }
        let (compressed, size, offset) =
            (to_usize(compressed)?, to_usize(size)?, to_usize(offset)?);
        if get32(bytes, offset)? != LOCAL {
            return Err(ZipError::Damaged(format!("the header of `{name}` is missing")));
        }
        let data_at = offset
            + 30
            + usize::from(get16(bytes, offset + 26)?)
            + usize::from(get16(bytes, offset + 28)?);
        let raw = data_at
            .checked_add(compressed)
            .and_then(|stop| bytes.get(data_at..stop))
            .ok_or_else(|| ZipError::Damaged(format!("`{name}` runs past the file")))?;
        let data = match method {
            STORED => raw.to_vec(),
            DEFLATED => {
                // One byte more than declared tells a lying size apart.
                // Never more room up front than deflate can give back.
                let mut data = Vec::with_capacity(size.min(raw.len().saturating_mul(1032)));
                flate2::read::DeflateDecoder::new(raw)
                    .take(size as u64 + 1)
                    .read_to_end(&mut data)?;
                data
            }
            _ => return Err(unsupported("compressed by a method other than deflate")),
        };
        if data.len() != size || crc32fast::hash(&data) != crc {
            return Err(ZipError::Damaged(format!("`{name}` does not match its checksum")));
        }
        entries.push(Entry { name, data });
    }
    Ok(entries)
}

/// Where the end-of-directory record starts: within the last 64 KiB and
/// 22 bytes (its comment may be up to 64 KiB long).
fn find_end(bytes: &[u8]) -> Option<usize> {
    let last = bytes.len().checked_sub(22)?;
    let first = last.saturating_sub(usize::from(u16::MAX));
    (first..=last).rev().find(|&i| bytes[i..i + 4] == END.to_le_bytes())
}

/// The values of a ZIP64 extra field among `extra`'s fields.
fn zip64_values(extra: &[u8]) -> Option<impl Iterator<Item = u64> + '_> {
    let mut at = 0;
    while at + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[at], extra[at + 1]]);
        let len = usize::from(u16::from_le_bytes([extra[at + 2], extra[at + 3]]));
        let body = extra.get(at + 4..at + 4 + len)?;
        if id == EXTRA64 {
            return Some(body.as_chunks::<8>().0.iter().map(|b| u64::from_le_bytes(*b)));
        }
        at += 4 + len;
    }
    None
}

fn to_usize(v: u64) -> Result<usize, ZipError> {
    usize::try_from(v).map_err(|_| ZipError::TooLarge("the archive, for this computer".into()))
}

fn put16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn get64(bytes: &[u8], at: usize) -> Result<u64, ZipError> {
    let b = bytes.get(at..at + 8).ok_or_else(|| ZipError::Damaged("cut short".into()))?;
    Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

fn get16(bytes: &[u8], at: usize) -> Result<u16, ZipError> {
    let b = bytes.get(at..at + 2).ok_or_else(|| ZipError::Damaged("cut short".into()))?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn get32(bytes: &[u8], at: usize) -> Result<u32, ZipError> {
    let b = bytes.get(at..at + 4).ok_or_else(|| ZipError::Damaged("cut short".into()))?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// MS-DOS time and date of UTC seconds since 1970, from 1980 on.
fn dos_time(seconds: u64) -> (u16, u16) {
    const Y1980: u64 = 315_532_800;
    let seconds = seconds.max(Y1980);
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let time = ((rest / 3600) << 11) | ((rest % 3600 / 60) << 5) | ((rest % 60) / 2);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let date = (((year - 1980).min(127) << 9) | (month << 5) | day) as u16;
    (time as u16, date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_round_trip() {
        let text = "data_x\n".repeat(200);
        let entries = [
            ("project.json", br#"{"version":1}"#.as_slice()),
            ("structures/1/rutile.cif", text.as_bytes()),
            ("empty", b"".as_slice()),
            ("ünïcode name.xyz", b"1\n\nH 0 0 0\n".as_slice()),
        ];
        let zip = write(&entries, 1_765_000_000).unwrap();
        assert!(zip.len() < text.len(), "repetitive text is deflated");
        let read = read(&zip).unwrap();
        let names: Vec<&str> = read.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, entries.map(|(n, _)| n));
        for (entry, (_, data)) in read.iter().zip(entries) {
            assert_eq!(entry.data, data);
        }
    }

    #[test]
    fn damage_and_strangers_are_errors() {
        assert!(matches!(read(b"not a zip at all, clearly"), Err(ZipError::NotZip)));
        let mut zip = write(&[("a.txt", b"hello hello hello hello".as_slice())], 0).unwrap();
        // Flip a byte of the stored data: the checksum no longer matches.
        let at = 30 + "a.txt".len() + 2;
        zip[at] ^= 0xFF;
        assert!(matches!(read(&zip), Err(ZipError::Damaged(_))));
        let cut = write(&[("a.txt", b"hello".as_slice())], 0).unwrap();
        assert!(read(&cut[..cut.len() - 30]).is_err());
    }

    #[test]
    fn archives_of_other_tools_read() {
        // Made by Python's zipfile: a deflated file, a stored one and a
        // directory.
        let zip: [u8; 300] = [
            0x50, 0x4b, 0x03, 0x04, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00,
            0x00, 0x00, 0x64, 0x69, 0x72, 0x2f, 0x50, 0x4b, 0x03, 0x04, 0x14, 0x00, 0x00, 0x00,
            0x08, 0x00, 0x83, 0x18, 0x22, 0x58, 0x82, 0x9d, 0xfe, 0x15, 0x08, 0x00, 0x00, 0x00,
            0x16, 0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x64, 0x69, 0x72, 0x2f, 0x61, 0x2e,
            0x74, 0x78, 0x74, 0x4b, 0x4c, 0x4a, 0x4e, 0xc4, 0x40, 0x5c, 0x00, 0x50, 0x4b, 0x03,
            0x04, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x83, 0x18, 0x22, 0x58, 0x0b, 0xf9, 0x43,
            0x56, 0x06, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x62,
            0x2e, 0x74, 0x78, 0x74, 0x73, 0x74, 0x6f, 0x72, 0x65, 0x64, 0x50, 0x4b, 0x01, 0x02,
            0x14, 0x00, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x01, 0x00, 0x00, 0x00, 0x00,
            0x64, 0x69, 0x72, 0x2f, 0x50, 0x4b, 0x01, 0x02, 0x14, 0x00, 0x14, 0x00, 0x00, 0x00,
            0x08, 0x00, 0x83, 0x18, 0x22, 0x58, 0x82, 0x9d, 0xfe, 0x15, 0x08, 0x00, 0x00, 0x00,
            0x16, 0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x80, 0x01, 0x22, 0x00, 0x00, 0x00, 0x64, 0x69, 0x72, 0x2f, 0x61, 0x2e,
            0x74, 0x78, 0x74, 0x50, 0x4b, 0x01, 0x02, 0x14, 0x00, 0x14, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x83, 0x18, 0x22, 0x58, 0x0b, 0xf9, 0x43, 0x56, 0x06, 0x00, 0x00, 0x00, 0x06,
            0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x80, 0x01, 0x51, 0x00, 0x00, 0x00, 0x62, 0x2e, 0x74, 0x78, 0x74, 0x50, 0x4b,
            0x05, 0x06, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x03, 0x00, 0x9c, 0x00, 0x00, 0x00,
            0x7a, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let entries = read(&zip).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["dir/a.txt", "b.txt"], "the directory is skipped");
        assert_eq!(
            entries[0].data,
            b"abcabcabcabcabcabcabc
"
        );
        assert_eq!(entries[1].data, b"stored");
        assert!(read(&zip[..40]).is_err(), "a lone header is not an archive");
    }

    #[test]
    fn zip64_fields_round_trip() {
        // With the limits lowered, every value past them goes through ZIP64.
        let big = "0123456789abcdef".repeat(64);
        let entries = [
            ("first.txt", b"small".as_slice()),
            ("big.txt", big.as_bytes()),
            ("last", b"end".as_slice()),
        ];
        for limits in [
            Limits { bytes: 16, entries: LIMITS.entries },
            Limits { bytes: LIMITS.bytes, entries: 2 },
            Limits { bytes: 1, entries: 1 },
        ] {
            let zip = write_within(&entries, 0, limits).unwrap();
            let read = read(&zip).unwrap();
            assert_eq!(read.len(), entries.len());
            for (entry, (name, data)) in read.iter().zip(entries) {
                assert_eq!((entry.name.as_str(), entry.data.as_slice()), (name, data));
            }
        }
        // The classic archive has no ZIP64 record.
        let zip = write(&entries, 0).unwrap();
        assert!(!zip.windows(4).any(|w| w == END64.to_le_bytes()));
        let zip = write_within(&entries, 0, Limits { bytes: 1, entries: 1 }).unwrap();
        assert!(zip.windows(4).any(|w| w == END64.to_le_bytes()));
    }

    #[test]
    fn dos_dates_count_from_1980() {
        // 2026-12-06 03:29:38 UTC.
        let (time, date) = dos_time(1_796_527_778);
        assert_eq!((date >> 9, date >> 5 & 15, date & 31), (46, 12, 6));
        assert_eq!((time >> 11, time >> 5 & 63, (time & 31) * 2), (3, 29, 38));
        assert_eq!(dos_time(0), (0, 1 << 5 | 1));
    }
}
