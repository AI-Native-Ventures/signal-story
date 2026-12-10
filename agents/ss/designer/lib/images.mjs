// R76: a lint, not the gate. The real reader is crates/ss-sitecheck (checks/images.rs at
// 526897f, rulings R90b, R93, R94): it reads png, jpeg, gif and webp headers only, no pixel
// is decoded. AVIF is not an allowed image type (R94).

import { CHECKER, LIMITS } from "./site-tables.generated.mjs";

/** The image kinds a Designer bundle may hold. */
export const IMAGE_EXTENSIONS = new Set(CHECKER.imageExtensions);
/** Most pixels one image may have, and the images of one page together, each use counted. */
export const MAX_IMAGE_PIXELS = LIMITS.imageMaxPixels;
export const MAX_PAGE_PIXELS = LIMITS.pageMaxPixels;

const UNREADABLE =
  "the image header cannot be read (png, jpeg, gif and webp headers are checked)";
const fail = (error) => ({ error });

const be16 = (b, at) => (at + 2 <= b.length ? b.readUInt16BE(at) : null);
const be32 = (b, at) => (at + 4 <= b.length ? b.readUInt32BE(at) : null);
const le16 = (b, at) => (at + 2 <= b.length ? b.readUInt16LE(at) : null);
const le24 = (b, at) =>
  at + 3 <= b.length ? b[at] | (b[at + 1] << 8) | (b[at + 2] << 16) : null;
const le32 = (b, at) => (at + 4 <= b.length ? b.readUInt32LE(at) : null);
const ascii = (b, from, to) => b.subarray(from, to).toString("latin1");

/** Width and height from the IHDR; every apng frame (fcTL) must lie inside the canvas. */
function png(b) {
  if (
    !b
      .subarray(0, 8)
      .equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) ||
    ascii(b, 12, 16) !== "IHDR"
  )
    return fail(UNREADABLE);
  const w = be32(b, 16);
  const h = be32(b, 20);
  if (w === null || h === null) return fail(UNREADABLE);
  let at = 8;
  for (;;) {
    const len = be32(b, at);
    if (len === null || at + 8 > b.length) break;
    const kind = ascii(b, at + 4, at + 8);
    if (kind === "fcTL") {
      const fw = be32(b, at + 12);
      const fh = be32(b, at + 16);
      const x = be32(b, at + 20);
      const y = be32(b, at + 24);
      if (fw !== null && fh !== null && x !== null && y !== null) {
        if (fw > w || fh > h || x + fw > w || y + fh > h)
          return fail("an apng frame is larger than the canvas of the image");
      }
    }
    if (kind === "IEND") break;
    at += 12 + len;
  }
  return { w, h };
}

/** Skip the data sub-blocks that start at `at`; null at the end of the file. */
function gifSubBlocks(b, at) {
  for (;;) {
    if (at >= b.length) return null;
    const n = b[at];
    at += 1;
    if (n === 0) return at;
    at += n;
  }
}

/** The logical screen; every frame (image descriptor) must lie inside it. */
function gif(b) {
  const head = ascii(b, 0, 6);
  if (head !== "GIF87a" && head !== "GIF89a") return fail(UNREADABLE);
  const sw = le16(b, 6);
  const sh = le16(b, 8);
  if (sw === null || sh === null || b.length < 11) return fail(UNREADABLE);
  const flags = b[10];
  let at = 13;
  if (flags & 0x80) at += 3 << ((flags & 7) + 1);
  while (at < b.length) {
    const intro = b[at];
    if (intro === 0x3b) break;
    if (intro === 0x21) {
      const next = gifSubBlocks(b, at + 2);
      if (next === null) break;
      at = next;
    } else if (intro === 0x2c) {
      const left = le16(b, at + 1);
      const top = le16(b, at + 3);
      const w = le16(b, at + 5);
      const h = le16(b, at + 7);
      if (
        left === null ||
        top === null ||
        w === null ||
        h === null ||
        at + 9 >= b.length
      )
        break;
      const local = b[at + 9];
      if (w > sw || h > sh || left + w > sw || top + h > sh)
        return fail(
          "a gif frame is larger than the logical screen of the image",
        );
      at += 10;
      if (local & 0x80) at += 3 << ((local & 7) + 1);
      const next = gifSubBlocks(b, at + 1);
      if (next === null) break;
      at = next;
    } else return fail(UNREADABLE);
  }
  return { w: sw, h: sh };
}

/** The first SOF only. */
function jpeg(b) {
  if (b[0] !== 0xff || b[1] !== 0xd8) return fail(UNREADABLE);
  let i = 2;
  for (;;) {
    if (b[i] !== 0xff) return fail(UNREADABLE);
    while (b[i + 1] === 0xff) i++;
    const marker = b[i + 1];
    if (marker === undefined) return fail(UNREADABLE);
    i += 2;
    if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) continue;
    if (marker === 0xd9 || marker === 0xda) return fail(UNREADABLE);
    const length = be16(b, i);
    if (length === null || length < 2) return fail(UNREADABLE);
    const isFrame =
      marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker);
    if (isFrame) {
      const h = be16(b, i + 3);
      const w = be16(b, i + 5);
      if (w === null || h === null) return fail(UNREADABLE);
      return { w, h };
    }
    i += length;
  }
}

function webpBitstream(b, kind, at) {
  if (kind === "VP8 ") {
    if (b[at + 3] !== 0x9d || b[at + 4] !== 0x01 || b[at + 5] !== 0x2a)
      return null;
    const w = le16(b, at + 6);
    const h = le16(b, at + 8);
    return w === null || h === null ? null : { w: w & 0x3fff, h: h & 0x3fff };
  }
  if (kind === "VP8L") {
    if (b[at] !== 0x2f) return null;
    const bits = le32(b, at + 1);
    if (bits === null) return null;
    return { w: (bits & 0x3fff) + 1, h: ((bits >>> 14) & 0x3fff) + 1 };
  }
  return null;
}

function webpChunks(b, at, end, canvas, depth) {
  while (at + 8 <= end) {
    const kind = ascii(b, at, at + 4);
    const size = le32(b, at + 4);
    if (size === null) break;
    const data = at + 8;
    const s = webpBitstream(b, kind, data);
    if (s && (s.w > canvas.w || s.h > canvas.h)) return false;
    if (kind === "ANMF" && depth === 0) {
      const x = le24(b, data);
      const y = le24(b, data + 3);
      const fw = le24(b, data + 6);
      const fh = le24(b, data + 9);
      if (x !== null && y !== null && fw !== null && fh !== null) {
        if (2 * x + fw + 1 > canvas.w || 2 * y + fh + 1 > canvas.h)
          return false;
      }
      if (!webpChunks(b, data + 16, Math.min(data + size, end), canvas, 1))
        return false;
    }
    at = data + size + (size & 1);
  }
  return true;
}

function webp(b) {
  if (ascii(b, 0, 4) !== "RIFF" || ascii(b, 8, 12) !== "WEBP")
    return fail(UNREADABLE);
  const kind = ascii(b, 12, 16);
  if (kind === "VP8X") {
    const cw = le24(b, 24);
    const ch = le24(b, 27);
    if (cw === null || ch === null) return fail(UNREADABLE);
    const canvas = { w: cw + 1, h: ch + 1 };
    if (!webpChunks(b, 30, b.length, canvas, 0))
      return fail(
        "a webp bitstream or frame is larger than the canvas of the image",
      );
    return canvas;
  }
  return webpBitstream(b, kind, 20) ?? fail(UNREADABLE);
}

/** { w, h } from the header of a raster image of this extension, or { error }. */
export function imageDims(ext, bytes) {
  let d;
  if (ext === "png") d = png(bytes);
  else if (ext === "jpg" || ext === "jpeg") d = jpeg(bytes);
  else if (ext === "gif") d = gif(bytes);
  else if (ext === "webp") d = webp(bytes);
  else d = fail(UNREADABLE);
  if (d.error) return d;
  return d.w > 0 && d.h > 0 ? d : fail(UNREADABLE);
}
