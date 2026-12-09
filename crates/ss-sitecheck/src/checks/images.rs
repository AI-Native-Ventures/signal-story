//! Images and svg files, judged by how they are used (ruling R90b).
//!
//! Every local file used as an image (`img src`, `srcset`, css `url()`, icons,
//! svg `image`) is counted per file, and a page also counts what the
//! stylesheets it links use:
//!
//! - an svg file is used at most [`allow::SVG_USES_PER_PAGE`] times per page;
//! - a used png, jpeg, gif, webp or avif has its header read (no pixel is
//!   decoded): an unreadable header is refused, an image over
//!   [`allow::IMAGE_MAX_PIXELS`] is `html_too_complex`, and the images of one
//!   page, each counted once per use, may hold [`allow::PAGE_MAX_PIXELS`] at
//!   most.
//!
//! Images nothing uses are not read.

use std::collections::{HashMap, HashSet};

use super::files::{nfc, Names};
use super::urls::resolve;
use super::Sink;
use crate::allow;
use crate::{Bundle, Code, Limits};

/// What one scanned file used.
pub(super) struct FileUses {
    pub(super) name: String,
    pub(super) dir_nfc: String,
    pub(super) is_css: bool,
    /// Image files by the path as written, with the number of uses.
    pub(super) images: HashMap<String, usize>,
    /// Stylesheets linked, by the path as written.
    pub(super) linked_css: Vec<String>,
}

/// What a used file turned out to be.
enum Info {
    Svg,
    Raster(u64),
    /// Something else (an icon, a font): not judged here.
    Other,
}

fn be16(b: &[u8], at: usize) -> Option<u64> {
    let s = b.get(at..at + 2)?;
    Some(u64::from(u16::from_be_bytes([s[0], s[1]])))
}

fn le16(b: &[u8], at: usize) -> Option<u64> {
    let s = b.get(at..at + 2)?;
    Some(u64::from(u16::from_le_bytes([s[0], s[1]])))
}

fn be32(b: &[u8], at: usize) -> Option<u64> {
    let s = b.get(at..at + 4)?;
    Some(u64::from(u32::from_be_bytes([s[0], s[1], s[2], s[3]])))
}

fn le24(b: &[u8], at: usize) -> Option<u64> {
    let s = b.get(at..at + 3)?;
    Some(u64::from(s[0]) | u64::from(s[1]) << 8 | u64::from(s[2]) << 16)
}

fn le32(b: &[u8], at: usize) -> Option<u64> {
    let s = b.get(at..at + 4)?;
    Some(u64::from(u32::from_le_bytes([s[0], s[1], s[2], s[3]])))
}

fn png(b: &[u8]) -> Option<(u64, u64)> {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") || b.get(12..16)? != b"IHDR" {
        return None;
    }
    Some((be32(b, 16)?, be32(b, 20)?))
}

fn gif(b: &[u8]) -> Option<(u64, u64)> {
    if !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return None;
    }
    Some((le16(b, 6)?, le16(b, 8)?))
}

fn jpeg(b: &[u8]) -> Option<(u64, u64)> {
    if !b.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut i = 2;
    loop {
        if *b.get(i)? != 0xff {
            return None;
        }
        // Fill bytes.
        while *b.get(i + 1)? == 0xff {
            i += 1;
        }
        let marker = *b.get(i + 1)?;
        i += 2;
        match marker {
            // No length: standalone markers.
            0x01 | 0xd0..=0xd7 | 0xd8 => continue,
            // End of image or start of scan before any frame header.
            0xd9 | 0xda => return None,
            _ => {}
        }
        let length = usize::try_from(be16(b, i)?).ok()?;
        if length < 2 {
            return None;
        }
        let is_frame = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if is_frame {
            return Some((be16(b, i + 5)?, be16(b, i + 3)?));
        }
        i += length;
    }
}

fn webp(b: &[u8]) -> Option<(u64, u64)> {
    if !b.starts_with(b"RIFF") || b.get(8..12)? != b"WEBP" {
        return None;
    }
    match b.get(12..16)? {
        b"VP8 " => {
            if b.get(23..26)? != [0x9d, 0x01, 0x2a] {
                return None;
            }
            Some((le16(b, 26)? & 0x3fff, le16(b, 28)? & 0x3fff))
        }
        b"VP8L" => {
            if *b.get(20)? != 0x2f {
                return None;
            }
            let bits = le32(b, 21)?;
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => Some((1 + le24(b, 24)?, 1 + le24(b, 27)?)),
        _ => None,
    }
}

/// The largest `ispe` (image spatial extents) box in the first 64 KiB.
fn avif(b: &[u8]) -> Option<(u64, u64)> {
    if b.get(4..8)? != b"ftyp" {
        return None;
    }
    let head = &b[..b.len().min(64 * 1024)];
    let mut best: Option<(u64, u64)> = None;
    let mut from = 0;
    while let Some(off) = head
        .get(from..)
        .and_then(|r| r.windows(4).position(|w| w == b"ispe"))
    {
        let at = from + off;
        if let (Some(w), Some(h)) = (be32(head, at + 8), be32(head, at + 12)) {
            if best.is_none_or(|(bw, bh)| w * h > bw * bh) {
                best = Some((w, h));
            }
        }
        from = at + 4;
    }
    best
}

/// Width and height from the header of a raster image of this extension.
fn dimensions(ext: &str, bytes: &[u8]) -> Option<(u64, u64)> {
    let (w, h) = match ext {
        "png" => png(bytes),
        "jpg" | "jpeg" => jpeg(bytes),
        "gif" => gif(bytes),
        "webp" => webp(bytes),
        "avif" => avif(bytes),
        _ => return None,
    }?;
    (w > 0 && h > 0).then_some((w, h))
}

fn is_raster(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif")
}

/// Judge every use of an image or svg file in the bundle.
pub(super) fn judge(bundle: &Bundle, names: &Names, files: &[FileUses], sink: &mut Sink) {
    // Uses by file, with paths resolved to bundle names.
    let resolved: Vec<HashMap<String, usize>> = files
        .iter()
        .map(|f| {
            let mut m: HashMap<String, usize> = HashMap::new();
            for (raw, n) in &f.images {
                if let Some(key) = resolve(&f.dir_nfc, raw).filter(|k| names.has_key(k)) {
                    *m.entry(key).or_insert(0) += n;
                }
            }
            m
        })
        .collect();
    let needed: HashSet<&String> = resolved.iter().flat_map(HashMap::keys).collect();
    if needed.is_empty() {
        return;
    }

    // What each used file is.
    let mut infos: HashMap<String, Info> = HashMap::new();
    for (name, bytes) in bundle.files() {
        let key = nfc(name).into_owned();
        if !needed.contains(&key) {
            continue;
        }
        let ext = Limits::extension_of(&key);
        let info = if ext == "svg" {
            Info::Svg
        } else if is_raster(&ext) {
            match dimensions(&ext, bytes) {
                None => {
                    sink.push(
                        Code::HtmlNotAllowed,
                        Some(&key),
                        "the image header cannot be read (png, jpeg, gif, webp and avif headers are checked)",
                    );
                    Info::Other
                }
                Some((w, h)) => {
                    let pixels = w.saturating_mul(h);
                    if pixels > allow::IMAGE_MAX_PIXELS {
                        sink.push(
                            Code::HtmlTooComplex,
                            Some(&key),
                            &format!(
                                "the image is {w} x {h} pixels, the most is {} megapixels",
                                allow::IMAGE_MAX_PIXELS / allow::MEGAPIXEL
                            ),
                        );
                    }
                    Info::Raster(pixels)
                }
            }
        } else {
            Info::Other
        };
        infos.insert(key, info);
    }

    // Stylesheets by name, for the pages that link them.
    let css_index: HashMap<String, usize> = files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.is_css)
        .map(|(n, f)| (nfc(&f.name).into_owned(), n))
        .collect();

    for (n, file) in files.iter().enumerate() {
        let mut total = resolved[n].clone();
        let mut seen = HashSet::new();
        for raw in &file.linked_css {
            let Some(key) = resolve(&file.dir_nfc, raw) else {
                continue;
            };
            if let Some(&c) = css_index.get(&key) {
                if c != n && seen.insert(c) {
                    for (image, uses) in &resolved[c] {
                        *total.entry(image.clone()).or_insert(0) += uses;
                    }
                }
            }
        }
        let mut pixels = 0u64;
        for (image, uses) in &total {
            match infos.get(image) {
                Some(Info::Svg) if *uses > allow::SVG_USES_PER_PAGE => sink.push(
                    Code::HtmlTooComplex,
                    Some(&file.name),
                    &format!(
                        "the svg file {image} is used {uses} times on a page, the most is {}",
                        allow::SVG_USES_PER_PAGE
                    ),
                ),
                Some(Info::Raster(p)) => {
                    let uses = u64::try_from(*uses).unwrap_or(u64::MAX);
                    pixels = pixels.saturating_add(p.saturating_mul(uses));
                }
                _ => {}
            }
        }
        if pixels > allow::PAGE_MAX_PIXELS {
            sink.push(
                Code::HtmlTooComplex,
                Some(&file.name),
                &format!(
                    "the images of a page hold more than {} megapixels, each counted once per use",
                    allow::PAGE_MAX_PIXELS / allow::MEGAPIXEL
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(w: u32, h: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&[8, 6, 0, 0, 0]);
        v
    }

    #[test]
    fn headers_are_read() {
        assert_eq!(dimensions("png", &png_bytes(30, 40)), Some((30, 40)));
        assert_eq!(dimensions("png", &png_bytes(0, 40)), None);
        assert_eq!(dimensions("png", b"\x89PNG"), None);
        assert_eq!(dimensions("png", b"nope"), None);
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[10, 0, 20, 0]);
        assert_eq!(dimensions("gif", &gif), Some((10, 20)));
        let jpg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xff, 0xc0, 0, 11, 8, 0, 50, 0, 60, 3,
        ];
        assert_eq!(dimensions("jpg", &jpg), Some((60, 50)));
        assert_eq!(dimensions("jpeg", &jpg[..12]), None);
        assert_eq!(dimensions("jpg", &[0xff, 0xd8, 0xff, 0xda, 0, 2]), None);
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\n\0\0\0\0\0\0\0".to_vec();
        webp.extend_from_slice(&[99, 0, 0, 199, 0, 0]);
        assert_eq!(dimensions("webp", &webp), Some((100, 200)));
        let mut lossless = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        lossless.extend_from_slice(&((7u32) | (9u32 << 14)).to_le_bytes());
        assert_eq!(dimensions("webp", &lossless), Some((8, 10)));
        let mut avif = b"\0\0\0\x1cftypavif\0\0\0\0avifmif1".to_vec();
        avif.extend_from_slice(b"\0\0\0\x14ispe\0\0\0\0");
        avif.extend_from_slice(&300u32.to_be_bytes());
        avif.extend_from_slice(&200u32.to_be_bytes());
        assert_eq!(dimensions("avif", &avif), Some((300, 200)));
        assert_eq!(dimensions("ico", &avif), None);
    }
}
