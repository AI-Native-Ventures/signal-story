//! What a page uses, judged per page (rulings R90b and R93).
//!
//! Every local file used as an image (`img src`, `srcset`, css `url()`, icons,
//! svg `image`) is counted per file, and a page also counts what the
//! stylesheets it links use:
//!
//! - svg files are used at most [`allow::SVG_USES_PER_PAGE`] times per page, all
//!   svg files together (css may not use an svg file at all, see `urls`);
//! - a used png, jpeg, gif, webp or avif has its header read (no pixel is
//!   decoded): an unreadable header is refused, an image over
//!   [`allow::IMAGE_MAX_PIXELS`] is `html_too_complex`, and the images of one
//!   page, each counted once per use, may hold [`allow::PAGE_MAX_PIXELS`] at
//!   most. A header that could understate the drawn size is refused: a gif
//!   frame outside its logical screen, an apng frame outside its canvas, a webp
//!   bitstream or frame outside its canvas;
//! - the css of a page (its own style elements and attributes plus every css
//!   file it links, each once) is at most [`allow::CSS_PAGE_BYTES`].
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
    /// Bytes of css judged in the file.
    pub(super) css_bytes: usize,
}

/// What a used file turned out to be.
enum Info {
    Svg,
    Raster(u64),
    /// Something else (an icon, a font): not judged here.
    Other,
}

const UNREADABLE: &str =
    "the image header cannot be read (png, jpeg, gif, webp and avif headers are checked)";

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

type Dims = Result<(u64, u64), &'static str>;

/// Width and height from the IHDR, and every apng frame (`fcTL`) must lie
/// inside that canvas.
fn png(b: &[u8]) -> Dims {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") || b.get(12..16) != Some(b"IHDR") {
        return Err(UNREADABLE);
    }
    let (w, h) = be32(b, 16).zip(be32(b, 20)).ok_or(UNREADABLE)?;
    let mut at = 8;
    while let (Some(len), Some(kind)) = (be32(b, at), b.get(at + 4..at + 8)) {
        if kind == b"fcTL" {
            let frame = (
                be32(b, at + 12),
                be32(b, at + 16),
                be32(b, at + 20),
                be32(b, at + 24),
            );
            if let (Some(fw), Some(fh), Some(x), Some(y)) = frame {
                if fw > w || fh > h || x + fw > w || y + fh > h {
                    return Err("an apng frame is larger than the canvas of the image");
                }
            }
        }
        if kind == b"IEND" {
            break;
        }
        let Ok(len) = usize::try_from(len) else { break };
        at = at.saturating_add(12).saturating_add(len);
    }
    Ok((w, h))
}

/// Skip the data sub-blocks that start at `at`; `None` at the end of the file.
fn gif_sub_blocks(b: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let n = usize::from(*b.get(at)?);
        at += 1;
        if n == 0 {
            return Some(at);
        }
        at += n;
    }
}

/// The logical screen, and every frame (image descriptor) must lie inside it:
/// a browser sizes a gif by its frames, so a 1 x 1 screen with a 20,000 x 20,000
/// frame would otherwise hide the size.
fn gif(b: &[u8]) -> Dims {
    if !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return Err(UNREADABLE);
    }
    let (sw, sh) = le16(b, 6).zip(le16(b, 8)).ok_or(UNREADABLE)?;
    let flags = *b.get(10).ok_or(UNREADABLE)?;
    let mut at = 13;
    if flags & 0x80 != 0 {
        at += 3 << ((flags & 7) + 1);
    }
    while let Some(&introducer) = b.get(at) {
        match introducer {
            0x3b => break,
            0x21 => {
                let Some(next) = gif_sub_blocks(b, at + 2) else {
                    break;
                };
                at = next;
            }
            0x2c => {
                let (Some(left), Some(top), Some(w), Some(h), Some(&local)) = (
                    le16(b, at + 1),
                    le16(b, at + 3),
                    le16(b, at + 5),
                    le16(b, at + 7),
                    b.get(at + 9),
                ) else {
                    break;
                };
                if w > sw || h > sh || left + w > sw || top + h > sh {
                    return Err("a gif frame is larger than the logical screen of the image");
                }
                at += 10;
                if local & 0x80 != 0 {
                    at += 3 << ((local & 7) + 1);
                }
                // The minimum code size, then the data.
                let Some(next) = gif_sub_blocks(b, at + 1) else {
                    break;
                };
                at = next;
            }
            _ => return Err(UNREADABLE),
        }
    }
    Ok((sw, sh))
}

fn jpeg(b: &[u8]) -> Dims {
    if !b.starts_with(&[0xff, 0xd8]) {
        return Err(UNREADABLE);
    }
    let mut i = 2;
    loop {
        if b.get(i) != Some(&0xff) {
            return Err(UNREADABLE);
        }
        // Fill bytes.
        while b.get(i + 1) == Some(&0xff) {
            i += 1;
        }
        let marker = *b.get(i + 1).ok_or(UNREADABLE)?;
        i += 2;
        match marker {
            // No length: standalone markers.
            0x01 | 0xd0..=0xd7 | 0xd8 => continue,
            // End of image or start of scan before any frame header.
            0xd9 | 0xda => return Err(UNREADABLE),
            _ => {}
        }
        let length = be16(b, i)
            .and_then(|l| usize::try_from(l).ok())
            .filter(|l| *l >= 2)
            .ok_or(UNREADABLE)?;
        let is_frame = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if is_frame {
            return be16(b, i + 5).zip(be16(b, i + 3)).ok_or(UNREADABLE);
        }
        i += length;
    }
}

/// The width and height of a `VP8 ` or `VP8L` bitstream whose data starts at
/// `at`.
fn webp_bitstream(b: &[u8], kind: &[u8], at: usize) -> Option<(u64, u64)> {
    match kind {
        b"VP8 " => {
            if b.get(at + 3..at + 6)? != [0x9d, 0x01, 0x2a] {
                return None;
            }
            Some((le16(b, at + 6)? & 0x3fff, le16(b, at + 8)? & 0x3fff))
        }
        b"VP8L" => {
            if *b.get(at)? != 0x2f {
                return None;
            }
            let bits = le32(b, at + 1)?;
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        _ => None,
    }
}

/// Every bitstream and animation frame in `b[at..end]` must lie inside the
/// canvas.
fn webp_chunks(b: &[u8], mut at: usize, end: usize, canvas: (u64, u64), depth: u8) -> bool {
    while at + 8 <= end {
        let Some(kind) = b.get(at..at + 4) else {
            break;
        };
        let Some(size) = le32(b, at + 4).and_then(|s| usize::try_from(s).ok()) else {
            break;
        };
        let data = at + 8;
        if let Some((w, h)) = webp_bitstream(b, kind, data) {
            if w > canvas.0 || h > canvas.1 {
                return false;
            }
        }
        if kind == b"ANMF" && depth == 0 {
            let frame = (
                le24(b, data),
                le24(b, data + 3),
                le24(b, data + 6),
                le24(b, data + 9),
            );
            if let (Some(x), Some(y), Some(fw), Some(fh)) = frame {
                if 2 * x + fw + 1 > canvas.0 || 2 * y + fh + 1 > canvas.1 {
                    return false;
                }
            }
            let inner_end = data.saturating_add(size).min(end);
            if !webp_chunks(b, data + 16, inner_end, canvas, 1) {
                return false;
            }
        }
        at = data.saturating_add(size).saturating_add(size & 1);
    }
    true
}

/// A plain `VP8 ` or `VP8L` file gives its size; a `VP8X` file gives its
/// canvas, and every bitstream and frame inside must fit it.
fn webp(b: &[u8]) -> Dims {
    if !b.starts_with(b"RIFF") || b.get(8..12) != Some(b"WEBP") {
        return Err(UNREADABLE);
    }
    let kind = b.get(12..16).ok_or(UNREADABLE)?;
    match kind {
        b"VP8X" => {
            let canvas = (
                1 + le24(b, 24).ok_or(UNREADABLE)?,
                1 + le24(b, 27).ok_or(UNREADABLE)?,
            );
            if !webp_chunks(b, 30, b.len(), canvas, 0) {
                return Err("a webp bitstream or frame is larger than the canvas of the image");
            }
            Ok(canvas)
        }
        _ => webp_bitstream(b, kind, 20).ok_or(UNREADABLE),
    }
}

/// The largest `ispe` (image spatial extents) box in the first 64 KiB.
fn avif(b: &[u8]) -> Dims {
    if b.get(4..8) != Some(b"ftyp") {
        return Err(UNREADABLE);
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
    best.ok_or(UNREADABLE)
}

/// Width and height from the header of a raster image of this extension.
fn dimensions(ext: &str, bytes: &[u8]) -> Dims {
    let (w, h) = match ext {
        "png" => png(bytes),
        "jpg" | "jpeg" => jpeg(bytes),
        "gif" => gif(bytes),
        "webp" => webp(bytes),
        "avif" => avif(bytes),
        _ => Err(UNREADABLE),
    }?;
    if w > 0 && h > 0 {
        Ok((w, h))
    } else {
        Err(UNREADABLE)
    }
}

fn is_raster(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif")
}

/// Judge every use of an image or svg file, and the css size, of every page.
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

    // What each used file is.
    let mut infos: HashMap<String, Info> = HashMap::new();
    if !needed.is_empty() {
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
                    Err(why) => {
                        sink.push(Code::HtmlNotAllowed, Some(&key), why);
                        Info::Other
                    }
                    Ok((w, h)) => {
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
        let mut css = file.css_bytes;
        let mut seen = HashSet::new();
        for raw in &file.linked_css {
            let Some(key) = resolve(&file.dir_nfc, raw) else {
                continue;
            };
            if let Some(&c) = css_index.get(&key) {
                if c != n && seen.insert(c) {
                    css = css.saturating_add(files[c].css_bytes);
                    for (image, uses) in &resolved[c] {
                        *total.entry(image.clone()).or_insert(0) += uses;
                    }
                }
            }
        }
        if !file.is_css && css > allow::CSS_PAGE_BYTES {
            sink.push(
                Code::HtmlTooComplex,
                Some(&file.name),
                &format!(
                    "the page uses {css} bytes of css (its own style elements and attributes plus the css files it links), the most is {}",
                    allow::CSS_PAGE_BYTES
                ),
            );
        }
        let (mut pixels, mut svg_uses) = (0u64, 0usize);
        for (image, uses) in &total {
            match infos.get(image) {
                Some(Info::Svg) => svg_uses = svg_uses.saturating_add(*uses),
                Some(Info::Raster(p)) => {
                    let uses = u64::try_from(*uses).unwrap_or(u64::MAX);
                    pixels = pixels.saturating_add(p.saturating_mul(uses));
                }
                _ => {}
            }
        }
        if svg_uses > allow::SVG_USES_PER_PAGE {
            sink.push(
                Code::HtmlTooComplex,
                Some(&file.name),
                &format!(
                    "svg files are used {svg_uses} times on a page, the most is {}",
                    allow::SVG_USES_PER_PAGE
                ),
            );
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
        v.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        v
    }

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut v = (data.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(data);
        v.extend_from_slice(&[0, 0, 0, 0]);
        v
    }

    fn fctl(w: u32, h: u32, x: u32, y: u32) -> Vec<u8> {
        let mut d = 0u32.to_be_bytes().to_vec();
        for n in [w, h, x, y] {
            d.extend_from_slice(&n.to_be_bytes());
        }
        d.extend_from_slice(&[0; 5]);
        chunk(b"fcTL", &d)
    }

    #[test]
    fn headers_are_read() {
        assert_eq!(dimensions("png", &png_bytes(30, 40)), Ok((30, 40)));
        assert!(dimensions("png", &png_bytes(0, 40)).is_err());
        assert!(dimensions("png", b"\x89PNG").is_err());
        assert!(dimensions("png", b"nope").is_err());
        let jpg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xff, 0xc0, 0, 11, 8, 0, 50, 0, 60, 3,
        ];
        assert_eq!(dimensions("jpg", &jpg), Ok((60, 50)));
        assert!(dimensions("jpeg", &jpg[..12]).is_err());
        assert!(dimensions("jpg", &[0xff, 0xd8, 0xff, 0xda, 0, 2]).is_err());
        let mut lossless = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        lossless.extend_from_slice(&((7u32) | (9u32 << 14)).to_le_bytes());
        assert_eq!(dimensions("webp", &lossless), Ok((8, 10)));
        let mut avif = b"\0\0\0\x1cftypavif\0\0\0\0avifmif1".to_vec();
        avif.extend_from_slice(b"\0\0\0\x14ispe\0\0\0\0");
        avif.extend_from_slice(&300u32.to_be_bytes());
        avif.extend_from_slice(&200u32.to_be_bytes());
        assert_eq!(dimensions("avif", &avif), Ok((300, 200)));
        assert!(dimensions("ico", &avif).is_err());
    }

    #[test]
    fn gif_frames_must_lie_inside_the_screen() {
        // Screen 10 x 20, no color table, one frame 10 x 20 with an empty image.
        let mut g = b"GIF89a".to_vec();
        g.extend_from_slice(&[10, 0, 20, 0, 0, 0, 0]);
        let frame = |left: u16, top: u16, w: u16, h: u16| {
            let mut f = vec![0x2c];
            for n in [left, top, w, h] {
                f.extend_from_slice(&n.to_le_bytes());
            }
            f.extend_from_slice(&[0, 2, 1, 0xaa, 0]);
            f
        };
        let mut ok = g.clone();
        ok.extend(frame(0, 0, 10, 20));
        ok.extend(frame(2, 3, 5, 5));
        ok.push(0x3b);
        assert_eq!(dimensions("gif", &ok), Ok((10, 20)));
        for (l, t, w, h) in [
            (0, 0, 11, 20),
            (0, 0, 10, 21),
            (1, 0, 10, 20),
            (0, 1, 10, 20),
        ] {
            let mut bad = g.clone();
            bad.extend(frame(0, 0, 1, 1));
            bad.extend(frame(l, t, w, h));
            bad.push(0x3b);
            assert!(dimensions("gif", &bad).is_err(), "{l} {t} {w} {h}");
        }
        // A graphic control extension in front, a global color table, a
        // truncated tail.
        let mut with_table = b"GIF89a".to_vec();
        with_table.extend_from_slice(&[10, 0, 20, 0, 0x80, 0, 0]);
        with_table.extend_from_slice(&[0; 6]);
        with_table.extend_from_slice(&[0x21, 0xf9, 4, 0, 0, 0, 0, 0]);
        with_table.extend(frame(0, 0, 10, 20));
        assert_eq!(dimensions("gif", &with_table), Ok((10, 20)));
        let mut cut = with_table.clone();
        cut.extend_from_slice(&[0x2c, 0, 0]);
        assert_eq!(dimensions("gif", &cut), Ok((10, 20)));
        let mut junk = g.clone();
        junk.push(0x99);
        assert!(dimensions("gif", &junk).is_err());
        assert!(dimensions("gif", b"GIF89").is_err());
    }

    #[test]
    fn apng_frames_must_lie_inside_the_canvas() {
        let mut ok = png_bytes(100, 50);
        ok.extend(fctl(100, 50, 0, 0));
        ok.extend(fctl(10, 10, 90, 40));
        ok.extend(chunk(b"IEND", &[]));
        assert_eq!(dimensions("png", &ok), Ok((100, 50)));
        for (w, h, x, y) in [
            (101, 50, 0, 0),
            (100, 51, 0, 0),
            (10, 10, 91, 0),
            (10, 10, 0, 41),
        ] {
            let mut bad = png_bytes(100, 50);
            bad.extend(fctl(w, h, x, y));
            assert!(dimensions("png", &bad).is_err(), "{w} {h} {x} {y}");
        }
    }

    #[test]
    fn webp_bitstreams_and_frames_must_lie_inside_the_canvas() {
        let vp8x = |w: u32, h: u32| {
            let mut v = b"RIFF\0\0\0\0WEBPVP8X\n\0\0\0\0\0\0\0".to_vec();
            v.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
            v.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
            v
        };
        let vp8l = |w: u32, h: u32| {
            let mut v = b"VP8L\x05\0\0\0\x2f".to_vec();
            v.extend_from_slice(&((w - 1) | ((h - 1) << 14)).to_le_bytes());
            v.push(0);
            v
        };
        let mut ok = vp8x(100, 100);
        ok.extend(vp8l(100, 100));
        assert_eq!(dimensions("webp", &ok), Ok((100, 100)));
        let mut bad = vp8x(1, 1);
        bad.extend(vp8l(20_000 % 16_384, 5_000));
        assert!(dimensions("webp", &bad).is_err());
        let anmf = |x: u32, y: u32, w: u32, h: u32, inner: Vec<u8>| {
            let mut d = Vec::new();
            for n in [x / 2, y / 2, w - 1, h - 1, 0] {
                d.extend_from_slice(&n.to_le_bytes()[..3]);
            }
            d.push(0);
            d.extend(inner);
            let mut v = b"ANMF".to_vec();
            v.extend_from_slice(&(d.len() as u32).to_le_bytes());
            v.extend(d);
            v
        };
        let mut frames = vp8x(100, 100);
        frames.extend(anmf(0, 0, 100, 100, vp8l(100, 100)));
        assert_eq!(dimensions("webp", &frames), Ok((100, 100)));
        let mut wide = vp8x(100, 100);
        wide.extend(anmf(0, 0, 101, 100, vp8l(100, 100)));
        assert!(dimensions("webp", &wide).is_err());
        let mut inner = vp8x(100, 100);
        inner.extend(anmf(0, 0, 100, 100, vp8l(5_000, 100)));
        assert!(dimensions("webp", &inner).is_err());
    }
}
