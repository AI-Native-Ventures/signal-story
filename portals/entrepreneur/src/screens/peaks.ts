/**
 * The 40 bars of a voice note's shape. The recorder samples how loud the microphone is a few times a second while it
 * records; `peaksFromLevels` turns those samples, however many there are, into the 40 numbers the server stores (and the
 * office's player draws as bars).
 */

/** How many bars a take is reduced to. */
export const PEAK_COUNT = 40;

/** One loudness sample from the analyser's time-domain bytes (0 to 255, silence at 128): the biggest swing, 0 to 1. */
export function levelOf(bytes: ArrayLike<number>): number {
  let swing = 0;
  for (let i = 0; i < bytes.length; i += 1) {
    const away = Math.abs((bytes[i] ?? 128) - 128);
    if (away > swing) swing = away;
  }
  return Math.min(1, swing / 128);
}

/**
 * `levels` (each 0 to 1, taken at an even pace over the take) as `count` peaks, each 0 to 1, the loudest bar 1. Each bar is
 * the loudest sample in its share of the take. Fewer samples than bars (a very short take) repeat the nearest sample.
 * A silent or empty take is all zeros: there is nothing to scale.
 */
export function peaksFromLevels(
  levels: readonly number[],
  count: number = PEAK_COUNT,
): number[] {
  const n = levels.length;
  if (n === 0) return Array.from({ length: count }, () => 0);
  const clean = levels.map((level) =>
    Number.isFinite(level) ? Math.min(1, Math.max(0, level)) : 0,
  );
  const bars: number[] = [];
  for (let i = 0; i < count; i += 1) {
    const from = Math.min(n - 1, Math.floor((i * n) / count));
    const to = Math.max(from + 1, Math.floor(((i + 1) * n) / count));
    let loudest = 0;
    for (let j = from; j < Math.min(to, n); j += 1)
      loudest = Math.max(loudest, clean[j] ?? 0);
    bars.push(loudest);
  }
  const top = Math.max(...bars);
  if (top === 0) return bars;
  return bars.map((bar) => Math.round((bar / top) * 1000) / 1000);
}
