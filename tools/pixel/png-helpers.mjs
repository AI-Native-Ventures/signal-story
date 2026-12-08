// Test helpers: build PNG buffers in memory so no PNG fixtures are committed.
import { PNG } from "pngjs";

function rgb(hex) {
  const n = Number.parseInt(hex.replace("#", ""), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function paint(png, x0, y0, bw, bh, hex) {
  const [r, g, b] = rgb(hex);
  for (let y = y0; y < y0 + bh; y++) {
    for (let x = x0; x < x0 + bw; x++) {
      const i = (png.width * y + x) << 2;
      png.data[i] = r;
      png.data[i + 1] = g;
      png.data[i + 2] = b;
      png.data[i + 3] = 255;
    }
  }
}

/** A w x h image filled with one colour. */
export function solid(w, h, hex) {
  const png = new PNG({ width: w, height: h });
  paint(png, 0, 0, w, h, hex);
  return PNG.sync.write(png);
}

/** A white w x h image with a bw x bh block of `hex` in the top-left corner. */
export function withBlock(w, h, bw, bh, hex) {
  const png = new PNG({ width: w, height: h });
  paint(png, 0, 0, w, h, "#FFFFFF");
  paint(png, 0, 0, bw, bh, hex);
  return PNG.sync.write(png);
}

/** Width and height of a PNG buffer. */
export function pngSize(buf) {
  const { width, height } = PNG.sync.read(buf);
  return { width, height };
}
