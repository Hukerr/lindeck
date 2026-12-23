//! Read the release number from a validated Windows client or installer without running it.
//! The PC download feed publishes major.minor.patch, omitting the PE build number.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(super) fn release(raw: &str) -> Option<[u16; 3]> {
    let raw = raw.trim();
    let raw = raw.strip_prefix(['v', 'V']).unwrap_or(raw);
    let mut parts = raw.split('.').map(|s| {
        if s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse::<u16>().ok()
        } else {
            None
        }
    });
    let version = [parts.next()??, parts.next()??, parts.next()??];
    if let Some(build) = parts.next() {
        build?;
    }
    (version != [0; 3] && parts.next().is_none()).then_some(version)
}

fn read_at<const N: usize>(file: &mut File, offset: u64) -> Option<[u8; N]> {
    let mut buf = [0; N];
    file.seek(SeekFrom::Start(offset)).ok()?;
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn word(buf: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

fn dword(buf: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

// Resource offsets are relative to the directory root. Follow only the three
// levels of RT_VERSION (type, name, language), never arbitrary recursive links.
fn resource_entry(data: &[u8], dir: usize, id: Option<u32>) -> Option<u32> {
    let count = usize::from(word(data, dir + 12)?) + usize::from(word(data, dir + 14)?);
    let start = dir + 16;
    for entry in data.get(start..start + count * 8)?.chunks_exact(8) {
        if id.is_none() || id == dword(entry, 0) {
            return dword(entry, 4);
        }
    }
    None
}

fn product_release(data: &[u8], rva: u32) -> Option<[u16; 3]> {
    const DIRECTORY: u32 = 1 << 31;
    let names = resource_entry(data, 0, Some(16))?.checked_sub(DIRECTORY)?;
    let langs = resource_entry(data, names as usize, None)?.checked_sub(DIRECTORY)?;
    let entry = resource_entry(data, langs as usize, None)? as usize;
    let offset = dword(data, entry)?.checked_sub(rva)? as usize;
    let size = dword(data, entry + 4)? as usize;
    let block = data.get(offset..offset.checked_add(size)?)?;
    // VS_VERSION_INFO header and UTF-16 key are padded to 40 bytes, followed
    // by VS_FIXEDFILEINFO. ProductVersionMS/LS contain four 16-bit numbers.
    if !(92..=size).contains(&usize::from(word(block, 0)?))
        || word(block, 2)? != 52
        || !block
            .get(6..38)?
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .eq("VS_VERSION_INFO\0".encode_utf16())
        || dword(block, 40)? != 0xfeef04bd
    {
        return None;
    }
    let version = [word(block, 58)?, word(block, 56)?, word(block, 62)?];
    (version != [0; 3]).then_some(version)
}

pub(super) fn from_exe(path: &Path) -> Option<[u16; 3]> {
    let mut file = File::open(path).ok()?;
    let pe = u64::from(u32::from_le_bytes(read_at(&mut file, 60)?));
    let coff = read_at::<24>(&mut file, pe)?;
    let count = word(&coff, 6)?;
    if &coff[..4] != b"PE\0\0" || count > 96 {
        return None;
    }
    let table = pe + 24 + u64::from(word(&coff, 20)?);
    for i in 0..count {
        let section = read_at::<40>(&mut file, table + u64::from(i) * 40)?;
        if &section[..8] != b".rsrc\0\0\0" {
            continue;
        }
        let size = dword(&section, 16)? as usize;
        if size > 8 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0; size];
        file.seek(SeekFrom::Start(u64::from(dword(&section, 20)?)))
            .ok()?;
        file.read_exact(&mut data).ok()?;
        return product_release(&data, dword(&section, 12)?);
    }
    None
}
