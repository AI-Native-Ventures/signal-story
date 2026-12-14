//! Taking a website bundle in: stream the body to a temp file, then read the zip safely.
//!
//! A bundle is hostile input from an AI agent. Two steps, each with hard limits:
//!
//! 1. [`spool`] copies the request body to an unnamed temp file, hashing it as it goes, and stops
//!    the moment it passes [`MAX_ZIP_BYTES`] (25 MB). Nothing is held in memory but one chunk.
//! 2. [`unzip`] reads the archive from that file into a [`Bundle`] for the site checker.
//!    No name is trusted: an absolute path, a `..`, a backslash, a symlink or a name the checker's
//!    path rule refuses is recorded as a refusal and never read. At most [`MAX_ENTRIES`] entries
//!    (the count in the end-of-archive record is read first, before the directory is parsed),
//!    at most [`MAX_UNCOMPRESSED_BYTES`] (60 MB) unpacked across the archive, declared sizes added
//!    up before anything is inflated, every entry read through a running cap, and an entry whose
//!    unpacked size passes [`MAX_RATIO`] times its packed size is a zip bomb and ends the read.
//!
//! The loaded files never exceed the checker's own total (25 MB) plus one entry buffer, so the
//! peak memory of a read is far below 64 MB whatever the archive says about itself
//! ([`UnzipStats::peak_buffer_bytes`] reports it).
//!
//! Cost shape: one pass over the body, one pass over the archive. Work is bounded by the limits
//! above, not by what the archive claims. No database.

use std::io::{Read, Seek, SeekFrom};

use axum::body::Body;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use ss_sitecheck::{Bundle, Limits};
use zip::ZipArchive;

/// The most bytes a zip may have, enforced while the body streams in (25 MB).
pub const MAX_ZIP_BYTES: u64 = 25 * 1024 * 1024;
/// The most entries (files and folders) an archive may list.
pub const MAX_ENTRIES: usize = 2_000;
/// The most bytes the files of one archive may hold unpacked (60 MB).
pub const MAX_UNCOMPRESSED_BYTES: u64 = 60 * 1024 * 1024;
/// An entry that unpacks to more than this many times its packed size is a zip bomb.
pub const MAX_RATIO: u64 = 100;
/// Room allowed over the ratio for a tiny entry, so a 40 byte file of repeated letters is not a
/// bomb. The ratio only starts to matter above this many unpacked bytes.
const RATIO_SLACK_BYTES: u64 = 64 * 1024;
/// The size of the read buffer used to inflate one entry.
const CHUNK: usize = 64 * 1024;

/// A body that was copied to disk.
#[derive(Debug)]
pub struct Spooled {
    /// The temp file, positioned anywhere (callers seek). It is removed when dropped.
    pub file: std::fs::File,
    /// The sha256 of every byte of the body.
    pub sha256: [u8; 32],
    /// How many bytes the body had.
    pub len: u64,
}

/// Why a body could not be taken in.
#[derive(Debug, PartialEq, Eq)]
pub enum SpoolError {
    /// The body is larger than the limit. Reading stopped at the limit.
    TooLarge,
    /// The connection or the disk failed.
    Io(String),
}

/// Copy `body` to a temp file, hashing it, and stop with [`SpoolError::TooLarge`] as soon as it
/// has more than `max` bytes. `declared` is the `Content-Length`, when the client sent one: a
/// declared size over the limit is refused before the first byte is read.
///
/// Cost shape: one pass, one chunk in memory.
pub async fn spool(body: Body, declared: Option<u64>, max: u64) -> Result<Spooled, SpoolError> {
    if declared.is_some_and(|d| d > max) {
        return Err(SpoolError::TooLarge);
    }
    let file = tempfile::tempfile().map_err(|e| SpoolError::Io(e.to_string()))?;
    let mut file = tokio::fs::File::from_std(file);
    let mut hasher = Sha256::new();
    let mut len: u64 = 0;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| SpoolError::Io(e.to_string()))?;
        let chunk_len = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
        len = len.saturating_add(chunk_len);
        if len > max {
            return Err(SpoolError::TooLarge);
        }
        hasher.update(&chunk);
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
            .await
            .map_err(|e| SpoolError::Io(e.to_string()))?;
    }
    tokio::io::AsyncWriteExt::flush(&mut file)
        .await
        .map_err(|e| SpoolError::Io(e.to_string()))?;
    Ok(Spooled {
        file: file.into_std().await,
        sha256: hasher.finalize().into(),
        len,
    })
}

/// What reading the archive did, for tests and for the cost line of the PR.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnzipStats {
    /// Entries the archive lists.
    pub entries: usize,
    /// Files loaded into the bundle.
    pub files_loaded: usize,
    /// Bytes inflated in all (what was actually written to memory by the reads).
    pub inflated_bytes: u64,
    /// The most bytes any one read buffer held at once, plus the loaded files at that moment.
    pub peak_buffer_bytes: u64,
}

/// A read archive.
#[derive(Debug)]
pub struct Unzipped {
    /// The files, for the checker. Entries that were refused are recorded in it.
    pub bundle: Bundle,
    /// What the read did.
    pub stats: UnzipStats,
}

/// An archive that could not be read, and what the read had done by then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnzipFailure {
    /// Why.
    pub error: UnzipError,
    /// What the read had done when it stopped (how many bytes it had inflated, at most).
    pub stats: UnzipStats,
}

/// Why an archive could not be read at all. Each one is a rejection of the whole upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnzipError {
    /// Not a zip, or damaged.
    NotAZip(String),
    /// The archive lists more entries than the limit (read from its end record, before the
    /// directory is parsed).
    TooManyEntries,
    /// The files would unpack to more than the limit, or a read passed it.
    TooBig,
    /// An entry unpacks to far more than its packed size.
    Bomb,
}

/// The entry count declared at the end of the archive, read without parsing the directory:
/// the plain end record's total, or the zip64 end record's total when the plain one says
/// "see zip64" (0xFFFF, which by itself means more than 65,534 entries). `None` only when no
/// end record is found in the last 64 KB: such an archive is not a zip the reader can open,
/// and the caller refuses it before any directory is parsed.
fn declared_entry_count<R: Read + Seek>(reader: &mut R, len: u64) -> std::io::Result<Option<u64>> {
    const EOCD_MIN: u64 = 22;
    const SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
    const ZIP64_LOCATOR: [u8; 4] = [0x50, 0x4b, 0x06, 0x07];
    const ZIP64_RECORD: [u8; 4] = [0x50, 0x4b, 0x06, 0x06];
    if len < EOCD_MIN {
        return Ok(None);
    }
    let window = len.min(EOCD_MIN + u64::from(u16::MAX));
    reader.seek(SeekFrom::Start(len - window))?;
    let mut tail = vec![0u8; usize::try_from(window).unwrap_or(0)];
    reader.read_exact(&mut tail)?;
    // The last signature wins: a comment may contain the signature, never after the record.
    let Some(at) = tail
        .windows(4)
        .enumerate()
        .rev()
        .find(|(i, w)| *w == SIGNATURE && i + 22 <= tail.len())
        .map(|(i, _)| i)
    else {
        return Ok(None);
    };
    let total = u16::from_le_bytes([tail[at + 10], tail[at + 11]]);
    if total != u16::MAX {
        reader.seek(SeekFrom::Start(0))?;
        return Ok(Some(u64::from(total)));
    }
    // Zip64: the locator (20 bytes, just before the plain record) names the zip64 record,
    // whose total-entries field sits 32 bytes in. Anything unreadable here still means the
    // count is over every limit we have, so answer the largest count rather than skipping.
    let over_limit = |reader: &mut R| -> std::io::Result<Option<u64>> {
        let _ = reader.seek(SeekFrom::Start(0));
        Ok(Some(u64::MAX))
    };
    let Some(locator) = tail
        .windows(4)
        .enumerate()
        .rev()
        .find(|(i, w)| *w == ZIP64_LOCATOR && i + 20 <= tail.len())
        .map(|(i, _)| i)
    else {
        return over_limit(reader);
    };
    let record_at = u64::from_le_bytes([
        tail[locator + 8],
        tail[locator + 9],
        tail[locator + 10],
        tail[locator + 11],
        tail[locator + 12],
        tail[locator + 13],
        tail[locator + 14],
        tail[locator + 15],
    ]);
    if reader.seek(SeekFrom::Start(record_at)).is_err() {
        return over_limit(reader);
    }
    let mut record = [0u8; 56];
    if reader.read_exact(&mut record).is_err() || record[..4] != ZIP64_RECORD {
        return over_limit(reader);
    }
    let total64 = u64::from_le_bytes(record[32..40].try_into().unwrap_or([0; 8]));
    reader.seek(SeekFrom::Start(0))?;
    Ok(Some(total64))
}

/// Read an archive of `len` bytes into a [`Bundle`], within the limits in the module docs.
/// `limits` are the site checker's limits: names are judged by its path rule and sizes by its
/// per-file and total caps (a file over a cap is recorded, not loaded, so the checker reports it).
pub fn unzip<R: Read + Seek>(
    reader: R,
    len: u64,
    limits: &Limits,
) -> Result<Unzipped, UnzipFailure> {
    let mut stats = UnzipStats::default();
    match read_archive(reader, len, limits, &mut stats) {
        Ok(bundle) => Ok(Unzipped { bundle, stats }),
        Err(error) => Err(UnzipFailure { error, stats }),
    }
}

fn read_archive<R: Read + Seek>(
    mut reader: R,
    len: u64,
    limits: &Limits,
    stats: &mut UnzipStats,
) -> Result<Bundle, UnzipError> {
    match declared_entry_count(&mut reader, len) {
        Ok(Some(count)) => {
            let cap = u64::try_from(MAX_ENTRIES).unwrap_or(u64::MAX);
            if count > cap {
                return Err(UnzipError::TooManyEntries);
            }
        }
        // No end record: not a zip, refused before the directory is parsed at all.
        Ok(None) => {
            return Err(UnzipError::NotAZip(
                "no end of central directory".to_owned(),
            ))
        }
        Err(e) => return Err(UnzipError::NotAZip(e.to_string())),
    }
    let mut archive = ZipArchive::new(reader).map_err(|e| UnzipError::NotAZip(e.to_string()))?;
    let entries = archive.len();
    if entries > MAX_ENTRIES {
        return Err(UnzipError::TooManyEntries);
    }

    // Declared sizes first: an archive that says it holds more than the limit is refused before
    // anything is inflated. The numbers may lie, so every read below is capped too.
    let mut declared_total: u64 = 0;
    for i in 0..entries {
        let entry = archive
            .by_index_raw(i)
            .map_err(|e| UnzipError::NotAZip(e.to_string()))?;
        declared_total = declared_total.saturating_add(entry.size());
        if declared_total > MAX_UNCOMPRESSED_BYTES {
            return Err(UnzipError::TooBig);
        }
    }

    let mut bundle = Bundle::with_entry_cap(limits.max_files.saturating_add(1));
    stats.entries = entries;
    let mut loaded_bytes: u64 = 0;
    let mut buffer = vec![0u8; CHUNK];

    for i in 0..entries {
        if bundle.entry_count() > limits.max_files {
            // The checker reports too_many_files; reading more would only cost time.
            break;
        }
        // Metadata first, from the directory, without inflating.
        let (name, is_dir, declared, packed, link, encrypted) = {
            let entry = archive
                .by_index_raw(i)
                .map_err(|e| UnzipError::NotAZip(e.to_string()))?;
            let link = entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170_000 == 0o120_000);
            (
                entry.name().to_owned(),
                entry.is_dir(),
                entry.size(),
                entry.compressed_size(),
                link,
                entry.encrypted(),
            )
        };
        if is_dir {
            // A folder entry holds nothing. Its name still has to be a safe one.
            let trimmed = name.trim_end_matches('/');
            if let Some(why) = limits.path_problem(trimmed) {
                bundle.reject(name, why);
            }
            continue;
        }
        if link {
            bundle.reject(name, "symlink");
            continue;
        }
        if encrypted {
            bundle.reject(name, "encrypted");
            continue;
        }
        if let Some(why) = limits.path_problem(&name) {
            bundle.reject(name, why);
            continue;
        }
        if declared > limits.max_file_bytes
            || loaded_bytes.saturating_add(declared) > limits.max_total_bytes
        {
            bundle.skip_oversize(name, declared);
            continue;
        }

        let mut entry = match archive.by_index(i) {
            Ok(entry) => entry,
            Err(_) => {
                bundle.reject(name, "unreadable");
                continue;
            }
        };
        // The cap of this one read: the checker's per-file limit, and the ratio.
        let ratio_cap = packed.saturating_mul(MAX_RATIO).max(RATIO_SLACK_BYTES);
        let mut data: Vec<u8> =
            Vec::with_capacity(usize::try_from(declared.min(1 << 20)).unwrap_or(0));
        let mut read_total: u64 = 0;
        let mut damaged = false;
        loop {
            let n = match entry.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => {
                    damaged = true;
                    break;
                }
            };
            let n64 = u64::try_from(n).unwrap_or(u64::MAX);
            read_total = read_total.saturating_add(n64);
            stats.inflated_bytes = stats.inflated_bytes.saturating_add(n64);
            if stats.inflated_bytes > MAX_UNCOMPRESSED_BYTES {
                return Err(UnzipError::TooBig);
            }
            if read_total > limits.max_file_bytes {
                // A true size over the per-file limit that the directory did not admit.
                return Err(UnzipError::TooBig);
            }
            if read_total > ratio_cap {
                // Over the ratio: not worth another byte.
                return Err(UnzipError::Bomb);
            }
            data.extend_from_slice(&buffer[..n]);
            let held = loaded_bytes
                .saturating_add(u64::try_from(data.len()).unwrap_or(u64::MAX))
                .saturating_add(u64::try_from(buffer.len()).unwrap_or(u64::MAX));
            stats.peak_buffer_bytes = stats.peak_buffer_bytes.max(held);
        }
        if damaged {
            bundle.reject(name, "unreadable");
            continue;
        }
        loaded_bytes = loaded_bytes.saturating_add(read_total);
        stats.files_loaded += 1;
        bundle.insert(name, data);
    }
    Ok(bundle)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{Cursor, Write};

    use flate2::{Compress, Compression, FlushCompress};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    pub(crate) fn build(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let mut writer = ZipWriter::new(&mut out);
        for (name, bytes, method) in entries {
            let options = SimpleFileOptions::default().compression_method(*method);
            writer.start_file(*name, options).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
        out.into_inner()
    }

    fn read(bytes: &[u8]) -> Result<Unzipped, UnzipFailure> {
        unzip(Cursor::new(bytes), bytes.len() as u64, &Limits::default())
    }

    /// A raw deflate stream of `blocks` MiB of zeros, made from one compressed block repeated:
    /// each block is flushed on a byte boundary and the window is reset, so the copies are valid
    /// back to back. Nothing here compresses more than one MiB.
    pub(crate) fn deflate_of_zero_mib(blocks: usize) -> Vec<u8> {
        let one = vec![0u8; 1 << 20];
        let mut c = Compress::new(Compression::best(), false);
        let mut block = Vec::with_capacity(8 * 1024);
        c.compress_vec(&one, &mut block, FlushCompress::Full)
            .unwrap();
        let mut stream = Vec::with_capacity(block.len() * blocks + 16);
        for _ in 0..blocks {
            stream.extend_from_slice(&block);
        }
        // The closing empty block.
        let mut end = Vec::with_capacity(16);
        let mut c = Compress::new(Compression::best(), false);
        c.compress_vec(&[], &mut end, FlushCompress::Finish)
            .unwrap();
        stream.extend_from_slice(&end);
        stream
    }

    /// A zip with one deflated entry, written by hand so the sizes it declares can differ from
    /// what the stream really inflates to. The checksum is zero: the reader stops before it matters.
    pub(crate) fn crafted_zip(name: &str, stream: &[u8], declared_size: u32) -> Vec<u8> {
        let name = name.as_bytes();
        let packed = u32::try_from(stream.len()).unwrap();
        let name_len = u16::try_from(name.len()).unwrap();
        let mut out = Vec::new();
        // Local file header.
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&8u16.to_le_bytes()); // deflate
        out.extend_from_slice(&[0, 0, 0x21, 0]); // time, date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc
        out.extend_from_slice(&packed.to_le_bytes());
        out.extend_from_slice(&declared_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra length
        out.extend_from_slice(name);
        out.extend_from_slice(stream);
        let central_at = u32::try_from(out.len()).unwrap();
        // Central directory header.
        out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        out.extend_from_slice(&20u16.to_le_bytes()); // made by
        out.extend_from_slice(&20u16.to_le_bytes()); // needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&8u16.to_le_bytes()); // deflate
        out.extend_from_slice(&[0, 0, 0x21, 0]);
        out.extend_from_slice(&0u32.to_le_bytes()); // crc
        out.extend_from_slice(&packed.to_le_bytes());
        out.extend_from_slice(&declared_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&[0u8; 8]); // extra, comment, disk, internal attributes
        out.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        out.extend_from_slice(name);
        let central_len = u32::try_from(out.len()).unwrap() - central_at;
        // End of central directory.
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&central_len.to_le_bytes());
        out.extend_from_slice(&central_at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn an_ordinary_archive_loads_every_file() {
        let zip = build(&[
            ("index.html", b"<html></html>", CompressionMethod::Deflated),
            ("assets/1.png", &[7u8; 5000], CompressionMethod::Stored),
        ]);
        let got = read(&zip).unwrap();
        assert_eq!(got.stats.files_loaded, 2);
        assert_eq!(got.bundle.get("index.html"), Some(&b"<html></html>"[..]));
        assert_eq!(got.bundle.get("assets/1.png").map(<[u8]>::len), Some(5000));
    }

    #[test]
    fn a_dot_dot_name_is_recorded_not_loaded() {
        let zip = build(&[("../x.html", b"x", CompressionMethod::Stored)]);
        let got = read(&zip).unwrap();
        assert_eq!(got.stats.files_loaded, 0);
        assert!(got.bundle.get("../x.html").is_none());
        assert_eq!(got.bundle.entry_count(), 1);
    }

    #[test]
    fn a_gigabyte_of_zeros_under_a_megabyte_is_refused_before_anything_is_inflated() {
        // 953 MiB is a little under 1 GB; the zip is under 1 MiB.
        let stream = deflate_of_zero_mib(953);
        let zip = crafted_zip("big.html", &stream, 953 << 20);
        assert!(zip.len() < 1 << 20, "the bomb is {} bytes", zip.len());
        let failure = read(&zip).unwrap_err();
        assert_eq!(failure.error, UnzipError::TooBig);
        assert_eq!(failure.stats.inflated_bytes, 0, "nothing was inflated");
    }

    #[test]
    fn a_directory_that_lies_about_its_size_is_stopped_by_the_read_caps() {
        // The same stream, but the directory claims 1 MB. The read passes the checker's 8 MB
        // per-file cap long before the 60 MB total cap, and the memory held stays small.
        let stream = deflate_of_zero_mib(953);
        let zip = crafted_zip("big.html", &stream, 1 << 20);
        let failure = read(&zip).unwrap_err();
        assert!(matches!(
            failure.error,
            UnzipError::TooBig | UnzipError::Bomb
        ));
        assert!(
            failure.stats.inflated_bytes <= 9 << 20,
            "inflated {} bytes before it stopped",
            failure.stats.inflated_bytes
        );
        assert!(failure.stats.peak_buffer_bytes < 64 << 20);
    }

    #[test]
    fn a_ratio_over_a_hundred_is_a_bomb() {
        // 6 MiB of zeros packs to about 6 KB: ratio near 1000, under both size caps.
        let stream = deflate_of_zero_mib(6);
        let zip = crafted_zip("a.html", &stream, 6 << 20);
        let failure = read(&zip).unwrap_err();
        assert_eq!(failure.error, UnzipError::Bomb);
        assert!(failure.stats.inflated_bytes < 1 << 20);
    }

    #[test]
    fn a_small_file_of_repeated_letters_is_not_a_bomb() {
        let zip = build(&[("a.html", &vec![b'a'; 4000], CompressionMethod::Deflated)]);
        assert_eq!(read(&zip).unwrap().stats.files_loaded, 1);
    }

    #[test]
    fn too_many_entries_stop_before_the_directory_is_parsed() {
        let names: Vec<String> = (0..2_600).map(|i| format!("f{i}.txt")).collect();
        let entries: Vec<_> = names
            .iter()
            .map(|n| (n.as_str(), &b"x"[..], CompressionMethod::Stored))
            .collect();
        let zip = build(&entries);
        assert_eq!(read(&zip).unwrap_err().error, UnzipError::TooManyEntries);
    }

    #[test]
    fn two_thousand_and_one_entries_are_refused() {
        let names: Vec<String> = (0..2_001).map(|i| format!("f{i}.txt")).collect();
        let entries: Vec<_> = names
            .iter()
            .map(|n| (n.as_str(), &b"x"[..], CompressionMethod::Stored))
            .collect();
        let zip = build(&entries);
        assert_eq!(read(&zip).unwrap_err().error, UnzipError::TooManyEntries);
    }

    #[test]
    fn exactly_two_thousand_entries_load() {
        let names: Vec<String> = (0..2_000).map(|i| format!("f{i}.txt")).collect();
        let entries: Vec<_> = names
            .iter()
            .map(|n| (n.as_str(), &b"x"[..], CompressionMethod::Stored))
            .collect();
        let zip = build(&entries);
        let got = read(&zip).unwrap();
        assert_eq!(got.stats.entries, 2_000);
    }

    #[test]
    fn a_symlink_entry_is_recorded_not_loaded() {
        let mut out = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut out);
            writer
                .add_symlink("link.html", "index.html", SimpleFileOptions::default())
                .unwrap();
            writer.finish().unwrap();
        }
        let zip = out.into_inner();
        let got = read(&zip).unwrap();
        assert_eq!(
            got.stats.files_loaded, 0,
            "a symlink is never loaded as a file"
        );
        assert!(got.bundle.get("link.html").is_none());
        assert_eq!(
            got.bundle.entry_count(),
            1,
            "the refusal is recorded for the checker"
        );
    }

    /// The end-of-central-directory record of a zip with no comment: the last 22 bytes.
    fn eocd_at(zip: &[u8]) -> usize {
        zip.len() - 22
    }

    fn set_eocd_total(zip: &mut [u8], total: u16) {
        let at = eocd_at(zip);
        zip[at + 8..at + 10].copy_from_slice(&total.to_le_bytes());
        zip[at + 10..at + 12].copy_from_slice(&total.to_le_bytes());
    }

    /// Zero the central directory, so parsing it fails: anything answered after this came from
    /// the end record, not from the directory.
    fn corrupt_central_directory(zip: &mut [u8]) {
        let at = eocd_at(zip);
        let cd_at =
            u32::from_le_bytes([zip[at + 16], zip[at + 17], zip[at + 18], zip[at + 19]]) as usize;
        for byte in &mut zip[cd_at..at] {
            *byte = 0;
        }
    }

    /// A copy of `zip` whose zip64 end record declares `total` entries, with the plain end
    /// record saying "see zip64" the way a real zip64 archive does.
    fn with_zip64_declared(zip: &[u8], total: u64) -> Vec<u8> {
        let at = eocd_at(zip);
        let cd_size = u64::from(u32::from_le_bytes([
            zip[at + 12],
            zip[at + 13],
            zip[at + 14],
            zip[at + 15],
        ]));
        let cd_at = u64::from(u32::from_le_bytes([
            zip[at + 16],
            zip[at + 17],
            zip[at + 18],
            zip[at + 19],
        ]));
        let mut out = zip[..at].to_vec();
        let record_at = u64::try_from(out.len()).unwrap();
        // Zip64 end-of-central-directory record (56 bytes): the total entries field is at +32.
        out.extend_from_slice(&[0x50, 0x4b, 0x06, 0x06]);
        out.extend_from_slice(&44u64.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_at.to_le_bytes());
        // Zip64 locator (20 bytes) naming that record.
        out.extend_from_slice(&[0x50, 0x4b, 0x06, 0x07]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&record_at.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&zip[at..]);
        set_eocd_total(&mut out, u16::MAX);
        out
    }

    #[test]
    fn a_declared_count_over_the_cap_is_refused_before_the_directory_is_parsed() {
        let mut zip = build(&[
            ("a.txt", b"x", CompressionMethod::Stored),
            ("b.txt", b"y", CompressionMethod::Stored),
        ]);
        set_eocd_total(&mut zip, 2_001);
        corrupt_central_directory(&mut zip);
        assert_eq!(
            read(&zip).unwrap_err().error,
            UnzipError::TooManyEntries,
            "the count came from the end record: the directory was never parsed"
        );
    }

    #[test]
    fn a_zip64_declared_count_over_the_cap_is_refused_before_the_directory_is_parsed() {
        let zip = build(&[
            ("a.txt", b"x", CompressionMethod::Stored),
            ("b.txt", b"y", CompressionMethod::Stored),
        ]);
        let mut zip = with_zip64_declared(&zip, 2_601);
        corrupt_central_directory(&mut zip);
        assert_eq!(
            read(&zip).unwrap_err().error,
            UnzipError::TooManyEntries,
            "the zip64 count was read before the directory was parsed"
        );
    }

    #[test]
    fn garbage_is_not_a_zip() {
        assert!(matches!(
            read(b"this is not a zip file at all, just text")
                .unwrap_err()
                .error,
            UnzipError::NotAZip(_)
        ));
    }

    #[tokio::test]
    async fn the_spool_stops_at_the_limit_and_keeps_nothing_after_it() {
        let body = Body::from(vec![1u8; 1_000]);
        assert_eq!(
            spool(body, None, 999).await.unwrap_err(),
            SpoolError::TooLarge
        );
        let body = Body::from(vec![1u8; 1_000]);
        let ok = spool(body, None, 1_000).await.unwrap();
        assert_eq!(ok.len, 1_000);
        assert_eq!(
            ok.sha256,
            <[u8; 32]>::from(Sha256::digest(vec![1u8; 1_000]))
        );
        // A declared size over the limit is refused without reading.
        let body = Body::from(vec![1u8; 10]);
        assert_eq!(
            spool(body, Some(5_000), 1_000).await.unwrap_err(),
            SpoolError::TooLarge
        );
    }
}
