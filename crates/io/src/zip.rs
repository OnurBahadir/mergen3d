//! ZIP archives, as MERGEN3D project files (`.mergen`) are: entries stored
//! or deflated, UTF-8 names, no encryption and no ZIP64 (so under 4 GiB and
//! 65 535 entries). Archives made by other tools read too, within those
//! limits.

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
    #[error("too large for a ZIP archive without ZIP64: {0}")]
    TooLarge(String),
}

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
/// Version 2.0: deflate.
const VERSION: u16 = 20;
/// Names are UTF-8.
const UTF8_NAMES: u16 = 1 << 11;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;

/// Writes `entries` (name, contents) as a ZIP archive, deflating those that
/// shrink, stamped with `time` (UTC seconds since 1970; earlier than 1980
/// is written as 1980).
pub fn write(entries: &[(&str, &[u8])], time: u64) -> Result<Vec<u8>, ZipError> {
    if entries.len() > usize::from(u16::MAX) {
        return Err(ZipError::TooLarge(format!("{} entries", entries.len())));
    }
    let (dos_time, dos_date) = dos_time(time);
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let large = |what: &str| ZipError::TooLarge(format!("{what} of `{name}`"));
        let size = u32::try_from(data.len()).map_err(|_| large("the size"))?;
        let crc = crc32fast::hash(data);
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data)?;
        let deflated = encoder.finish()?;
        let (method, stored) =
            if deflated.len() < data.len() { (DEFLATED, &deflated[..]) } else { (STORED, data) };
        let compressed = u32::try_from(stored.len()).map_err(|_| large("the size"))?;
        let name_len = u16::try_from(name.len()).map_err(|_| large("the name"))?;
        let offset = u32::try_from(out.len()).map_err(|_| large("the offset"))?;

        put32(&mut out, LOCAL);
        for v in [VERSION, UTF8_NAMES, method, dos_time, dos_date] {
            put16(&mut out, v);
        }
        for v in [crc, compressed, size] {
            put32(&mut out, v);
        }
        put16(&mut out, name_len);
        put16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(stored);

        put32(&mut central, CENTRAL);
        for v in [VERSION, VERSION, UTF8_NAMES, method, dos_time, dos_date] {
            put16(&mut central, v);
        }
        for v in [crc, compressed, size] {
            put32(&mut central, v);
        }
        // Name, extra field, comment, disk, internal attributes.
        for v in [name_len, 0, 0, 0, 0] {
            put16(&mut central, v);
        }
        put32(&mut central, 0);
        put32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let start = u32::try_from(out.len()).map_err(|_| ZipError::TooLarge("the archive".into()))?;
    let length =
        u32::try_from(central.len()).map_err(|_| ZipError::TooLarge("the directory".into()))?;
    out.extend_from_slice(&central);
    put32(&mut out, END);
    let count = entries.len() as u16;
    for v in [0, 0, count, count] {
        put16(&mut out, v);
    }
    put32(&mut out, length);
    put32(&mut out, start);
    put16(&mut out, 0);
    Ok(out)
}

/// Reads every file of a ZIP archive (directories are skipped), checking
/// sizes and checksums.
pub fn read(bytes: &[u8]) -> Result<Vec<Entry>, ZipError> {
    let end = find_end(bytes).ok_or(ZipError::NotZip)?;
    let count = usize::from(get16(bytes, end + 10)?);
    let length = get32(bytes, end + 12)? as usize;
    let start = get32(bytes, end + 16)? as usize;
    if start == 0xFFFF_FFFF || count == 0xFFFF {
        return Err(ZipError::Unsupported { name: "the archive".into(), what: "ZIP64" });
    }
    let directory = bytes
        .get(start..start + length)
        .ok_or_else(|| ZipError::Damaged("the directory lies outside the file".into()))?;
    let mut entries = Vec::with_capacity(count);
    let mut at = 0;
    for _ in 0..count {
        if get32(directory, at)? != CENTRAL {
            return Err(ZipError::Damaged("a directory entry is missing".into()));
        }
        let flags = get16(directory, at + 8)?;
        let method = get16(directory, at + 10)?;
        let crc = get32(directory, at + 16)?;
        let compressed = get32(directory, at + 20)? as usize;
        let size = get32(directory, at + 24)? as usize;
        let name_len = usize::from(get16(directory, at + 28)?);
        let skip =
            usize::from(get16(directory, at + 30)?) + usize::from(get16(directory, at + 32)?);
        let offset = get32(directory, at + 42)? as usize;
        let name = directory
            .get(at + 46..at + 46 + name_len)
            .ok_or_else(|| ZipError::Damaged("a name runs past the directory".into()))?;
        let name = String::from_utf8_lossy(name).into_owned();
        at += 46 + name_len + skip;
        if name.ends_with('/') {
            continue;
        }
        let unsupported = |what| ZipError::Unsupported { name: name.clone(), what };
        if flags & 1 != 0 {
            return Err(unsupported("encrypted"));
        }
        if [compressed, size, offset].contains(&0xFFFF_FFFF) {
            return Err(unsupported("ZIP64"));
        }
        if get32(bytes, offset)? != LOCAL {
            return Err(ZipError::Damaged(format!("the header of `{name}` is missing")));
        }
        let data_at = offset
            + 30
            + usize::from(get16(bytes, offset + 26)?)
            + usize::from(get16(bytes, offset + 28)?);
        let raw = bytes
            .get(data_at..data_at + compressed)
            .ok_or_else(|| ZipError::Damaged(format!("`{name}` runs past the file")))?;
        let data = match method {
            STORED => raw.to_vec(),
            DEFLATED => {
                // One byte more than declared tells a lying size apart.
                let mut data = Vec::with_capacity(size);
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

fn put16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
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
    fn dos_dates_count_from_1980() {
        // 2026-12-06 03:29:38 UTC.
        let (time, date) = dos_time(1_796_527_778);
        assert_eq!((date >> 9, date >> 5 & 15, date & 31), (46, 12, 6));
        assert_eq!((time >> 11, time >> 5 & 63, (time & 31) * 2), (3, 29, 38));
        assert_eq!(dos_time(0), (0, 1 << 5 | 1));
    }
}
