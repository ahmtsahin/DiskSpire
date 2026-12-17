//! Batched NTFS layout metadata. The only volume operation is the layout
//! control code. Never reconstruct paths or open files named by the response.
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{ERROR_HANDLE_EOF, GENERIC_READ},
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_SHARE_READ, FILE_SHARE_WRITE},
    System::IO::DeviceIoControl,
};

// winioctl.h. The project's windows-sys features include DeviceIoControl
// but not the Ioctl constants or the variable-length layout structures.
const FSCTL_QUERY_FILE_LAYOUT: u32 = 0x0009_0277;
const RESTART: u32 = 1;
const NAMES: u32 = 2;
const STREAMS: u32 = 4;
const EXTRA_INFORMATION: u32 = 16;
const WITHOUT_CLUSTERS: u32 = 32;
const OUTPUT_HEADER: usize = 16;
const FILE_HEADER: usize = 40;
const NAME_HEADER: usize = 24;
const STREAM_HEADER: usize = 48;
const FILE_NUMBER: u64 = 0x0000_ffff_ffff_ffff;
const DATA_ATTRIBUTE: u32 = 0x80;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// Issue one synchronous request at a time. Dropping the handle on callback
/// failure also drops the enumeration cursor, including on cancellation.
pub(super) fn enumerate(
    drive: u8,
    mut batch: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if !drive.is_ascii_uppercase() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(format!(r"\\.\{}:", char::from(drive)))?;

    // QUERY_FILE_LAYOUT_INPUT has zero filters, flags in its second DWORD,
    // and no request for full paths, extents or stream payloads.
    let mut input = [0u64; 4];
    let flags = RESTART | NAMES | STREAMS | EXTRA_INFORMATION | WITHOUT_CLUSTERS;
    input[0] = u64::from(flags) << 32;
    const BUFFER: usize = 4 * 1024 * 1024;
    let mut data = vec![0u64; BUFFER / 8];
    let mut previous = None;
    loop {
        let mut written = 0;
        // SAFETY: the live volume handle is synchronous. Input and output
        // are distinct, aligned, and allocated for exactly these byte counts.
        let success = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_QUERY_FILE_LAYOUT,
                input.as_ptr().cast(),
                std::mem::size_of_val(&input) as u32,
                data.as_mut_ptr().cast(),
                BUFFER as u32,
                &mut written,
                null_mut(),
            )
        };
        if success == 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) && previous.is_some() {
                Ok(())
            } else {
                Err(error)
            };
        }
        if written == 0 || written as usize > BUFFER {
            return Err(invalid());
        }
        // SAFETY: data was initialized and the reported size was checked.
        // The callback cannot retain a borrow after we reuse the buffer.
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), written as usize) };
        let (_, first) = header(bytes)?;
        let first_id = u64_at(first, 16)?;
        if previous == Some(first_id) {
            return Err(invalid());
        }
        previous = Some(first_id);
        batch(bytes)?;
        input[0] &= !(u64::from(RESTART) << 32);
    }
}

// Read fixed fields relative to an already bounded slice. The returned bytes
// need not have native struct alignment, even in a synthetic test.
fn u32_at(b: &[u8], at: usize) -> io::Result<u32> {
    let v = b.get(at..at + 4).ok_or_else(invalid)?;
    Ok(u32::from_le_bytes(v.try_into().unwrap()))
}

fn u64_at(b: &[u8], at: usize) -> io::Result<u64> {
    let v = b.get(at..at + 8).ok_or_else(invalid)?;
    Ok(u64::from_le_bytes(v.try_into().unwrap()))
}

fn header(b: &[u8]) -> io::Result<(usize, &[u8])> {
    let count = u32_at(b, 0)? as usize;
    let offset = u32_at(b, 4)? as usize;
    let files = b.get(offset..).ok_or_else(invalid)?;
    if offset < OUTPUT_HEADER || count == 0 || count > files.len() / FILE_HEADER {
        return Err(invalid());
    }
    Ok((count, files))
}

// All three chains use a positive relative offset or a zero terminator.
// Split before inspecting variable-length data so it cannot span entries.
fn entry(b: &[u8], link: usize, minimum: usize) -> io::Result<(&[u8], &[u8])> {
    let next = u32_at(b, link)? as usize;
    let end = if next == 0 { b.len() } else { next };
    if end < minimum || end > b.len() || (next != 0 && b.len() - end < minimum) {
        return Err(invalid());
    }
    Ok(b.split_at(end))
}

fn fields(b: &[u8]) -> io::Result<(&[u8], &[u8])> {
    let names = u32_at(b, 24)? as usize;
    let streams = u32_at(b, 28)? as usize;
    let extra = u32_at(b, 32)? as usize;
    let offsets = [names, streams, extra];
    for (i, &start) in offsets.iter().enumerate() {
        if start != 0 && (start < FILE_HEADER || start >= b.len() || offsets[..i].contains(&start)) {
            return Err(invalid());
        }
    }
    let section = |start| {
        if start == 0 {
            return &b[..0];
        }
        let end = offsets.iter().copied().filter(|&n| n > start).min().unwrap_or(b.len());
        &b[start..end]
    };
    if u32_at(b, 36)? as usize > section(extra).len() {
        return Err(invalid());
    }
    Ok((section(names), section(streams)))
}

fn logical_size(mut streams: &[u8]) -> io::Result<Option<u64>> {
    let mut result = None;
    while !streams.is_empty() {
        let (s, next) = entry(streams, 4, STREAM_HEADER)?;
        // Current NTFS volumes can return v1 even with the latest SDK.
        // Both layouts expose the fixed prefix through StreamIdentifierLength.
        if !matches!(u32_at(s, 0)?, 1 | 2) {
            return Err(invalid());
        }
        let len = u32_at(s, 44)? as usize;
        if len % 2 != 0 || len > 65_534 {
            return Err(invalid());
        }
        let label = s[STREAM_HEADER..].get(..len).ok_or_else(invalid)?;
        // An alternate data stream never establishes the file's logical size.
        if u32_at(s, 36)? == DATA_ATTRIBUTE
            && (label.is_empty() || label == b":\0:\0$\0D\0A\0T\0A\0")
        {
            let size = u64_at(s, 24)?;
            if size > i64::MAX as u64 || result.is_some() {
                return Err(invalid());
            }
            result = Some(size);
        }
        streams = next;
    }
    Ok(result)
}

struct Name<'a> {
    parent: u64,
    dos_only: bool,
    bytes: &'a [u8],
}

/// A name only serves to recognize excluded system folders. It is never opened
/// or sent on. Other systems and some Windows tools store names on NTFS that
/// ordinary paths do not allow, and one of them must not spoil the whole index.
fn component(bytes: &[u8]) -> OsString {
    let mut units = [0u16; 255];
    let name = &mut units[..bytes.len() / 2];
    for (u, pair) in name.iter_mut().zip(bytes.chunks_exact(2)) {
        *u = u16::from_le_bytes([pair[0], pair[1]]);
    }
    OsString::from_wide(name)
}

/// Emit a full file reference (including its sequence), parent reference,
/// single name, attributes, optional logical size and multiple-name flag.
pub(super) fn parse(
    b: &[u8],
    mut emit: impl FnMut(u64, u64, OsString, u32, Option<u64>, bool) -> io::Result<()>,
) -> io::Result<()> {
    let (count, mut files) = header(b)?;
    let mut names = Vec::with_capacity(2);
    for index in 0..count {
        let (file, next) = entry(files, 4, FILE_HEADER)?;
        if u32_at(file, 0)? != 1 || next.is_empty() != (index + 1 == count) {
            return Err(invalid());
        }
        files = next;
        let id = u64_at(file, 16)?;
        match id & FILE_NUMBER {
            5 => {
                emit(id, id, OsString::new(), FILE_ATTRIBUTE_DIRECTORY, None, false)?;
                continue;
            }
            0..=15 => continue,
            _ => {}
        }

        let attr = u32_at(file, 12)?;
        let (mut links, streams) = fields(file)?;
        let size = if attr & FILE_ATTRIBUTE_DIRECTORY == 0 {
            logical_size(streams)?
        } else {
            None
        };
        names.clear();
        let mut ordinary = 0;
        while !links.is_empty() {
            let (n, tail) = entry(links, 0, NAME_HEADER)?;
            let len = u32_at(n, 16)? as usize;
            let parent = u64_at(n, 8)?;
            if !(2..=510).contains(&len) || len % 2 != 0 || parent == 0 || parent == id {
                return Err(invalid());
            }
            let bytes = n[NAME_HEADER..].get(..len).ok_or_else(invalid)?;
            let dos_only = u32_at(n, 4)? & 3 == 2;
            if !dos_only {
                ordinary += 1;
            }
            names.push(Name { parent, dos_only, bytes });
            links = tail;
        }
        // A short alias alone must not make a file look multiply linked.
        // Retain short names if the filesystem returned no other names.
        let multiple = if ordinary == 0 { names.len() > 1 } else { ordinary > 1 };
        for name in &names {
            if !name.dos_only || ordinary == 0 {
                emit(id, name.parent, component(name.bytes), attr, size, multiple)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: u64 = (2 << 48) | 5;
    const FILE: u64 = (4 << 48) | 33;

    fn set32(b: &mut [u8], at: usize, n: u32) {
        b[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }

    fn set64(b: &mut [u8], at: usize, n: u64) {
        b[at..at + 8].copy_from_slice(&n.to_le_bytes());
    }

    fn append(b: &mut Vec<u8>, head: usize, text: &str) -> (usize, u32) {
        let start = b.len();
        b.resize(start + head, 0);
        b.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let len = (b.len() - start - head) as u32;
        b.resize(b.len().next_multiple_of(8), 0);
        (start, len)
    }

    fn sample(names: &[(&str, u32)], streams: &[(&str, u64)]) -> Vec<u8> {
        let mut b = vec![0; OUTPUT_HEADER + FILE_HEADER];
        set32(&mut b, 0, 1);
        set32(&mut b, 4, OUTPUT_HEADER as u32);
        set32(&mut b, OUTPUT_HEADER, 1);
        set64(&mut b, OUTPUT_HEADER + 16, FILE);
        let mut link = OUTPUT_HEADER + 24;
        let mut base = OUTPUT_HEADER;
        for &(name, flags) in names {
            let (start, size) = append(&mut b, NAME_HEADER, name);
            set32(&mut b, link, (start - base) as u32);
            set32(&mut b, start + 4, flags);
            set64(&mut b, start + 8, ROOT);
            set32(&mut b, start + 16, size);
            base = start;
            link = start;
        }
        base = OUTPUT_HEADER;
        link = base + 28;
        for &(name, bytes) in streams {
            let (start, size) = append(&mut b, STREAM_HEADER, name);
            set32(&mut b, link, (start - base) as u32);
            set32(&mut b, start, 2);
            set64(&mut b, start + 24, bytes);
            set32(&mut b, start + 36, DATA_ATTRIBUTE);
            set32(&mut b, start + 44, size);
            base = start;
            link = start + 4;
        }
        b
    }

    #[test]
    fn root_has_no_name_and_keeps_sequence_number() {
        let mut b = sample(&[], &[]);
        set64(&mut b, OUTPUT_HEADER + 16, ROOT);
        set32(&mut b, OUTPUT_HEADER + 4, FILE_HEADER as u32);
        set32(&mut b, 0, 2);
        b.extend_from_slice(&sample(&[], &[])[OUTPUT_HEADER..]);
        set64(&mut b, OUTPUT_HEADER + FILE_HEADER + 16, 11);
        let mut seen = 0;
        parse(&b, |id, parent, name, attr, size, many| {
            assert_eq!((id, parent, name, attr, size, many), (ROOT, ROOT, OsString::new(), 16, None, false));
            seen += 1;
            Ok(())
        }).unwrap();
        assert_eq!(seen, 1);
    }

    #[test]
    fn names_streams_and_cancellation() {
        let b = sample(
            &[("LONGNA~1", 2), ("長い名前", 1), ("other", 0)],
            &[(":alternate:$DATA", 101), ("::$DATA", 0)],
        );
        let mut seen = Vec::new();
        parse(&b, |id, parent, name, _, size, many| {
            assert_eq!((id, parent, size, many), (FILE, ROOT, Some(0), true));
            seen.push(name);
            Ok(())
        }).unwrap();
        assert_eq!(seen, [OsString::from("長い名前"), OsString::from("other")]);
        let error = parse(&b, |_, _, _, _, _, _| Err(io::ErrorKind::Interrupted.into())).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);

        for (stream, size) in [(":other:$DATA", None), ("", Some(42))] {
            let b = sample(&[("ONLY~1", 2)], &[(stream, 42)]);
            let mut rows = vec![];
            parse(&b, |_, _, name, _, n, many| {
                rows.push((name, n, many));
                Ok(())
            }).unwrap();
            assert_eq!(rows, [(OsString::from("ONLY~1"), size, false)]);
        }
    }

    #[test]
    fn both_known_stream_versions_use_the_same_data_size_fields() {
        let mut b = sample(&[("a", 1)], &[("::$DATA", 1234567)]);
        let stream = OUTPUT_HEADER + u32_at(&b[OUTPUT_HEADER..],28).unwrap() as usize;
        for version in [1,2,3,0] {
            set32(&mut b,stream,version);
            let mut observed = None;
            let result=parse(&b,|_,_,_,_,size,_|{observed=size;Ok(())});
            assert_eq!(result.is_ok(), matches!(version,1|2));
            assert_eq!(observed, matches!(version,1|2).then_some(1234567));
        }
    }

    #[test]
    fn unusual_names_do_not_spoil_the_index() {
        for odd in ["folder.", "space ", "a?b", "a:b", "a\\b", "line\nbreak", "*<>|\""] {
            let b = sample(&[(odd, 0)], &[("", 42)]);
            let mut rows = vec![];
            parse(&b, |_, _, name, _, size, _| {
                rows.push((name, size));
                Ok(())
            }).unwrap();
            assert_eq!(rows, [(OsString::from(odd), Some(42))]);
        }
    }

    #[test]
    fn rejects_invalid_boundaries_names_and_sizes() {
        let rejected = |b: &[u8]| parse(b, |_, _, _, _, _, _| Ok(())).is_err();
        let data = sample(&[("file", 1)], &[("", 42)]);
        for end in 0..data.len() {
            assert!(rejected(&data[..end]));
        }
        for (at, value) in [
            (0, 0), (4, u32::MAX), (16, 2), (20, 4), (40, 4), (44, u32::MAX),
            (56, 1), (72, 7), (72, 512), (88, 3), (92, 1),
        ] {
            let mut b = data.clone();
            set32(&mut b, at, value);
            assert!(rejected(&b), "offset {at}");
        }
        assert!(rejected(&sample(&[("", 0)], &[])));
        assert!(rejected(&sample(&[("a", 0)], &[("", u64::MAX)])));
        assert!(rejected(&sample(&[("a", 0)], &[("", 9), ("::$DATA", 7)])));
    }
}
