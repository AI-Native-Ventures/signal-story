// The pixel limit of a screen check. The spec says 0.5% of pixels at most; screens are held to 0.1%, because on a
// 1440 wide board 0.5% is thousands of pixels and hides a button that is 4px too short. A screen may get a looser limit
// (never above 0.5%) only through a named entry in the PINNED map of tests/visual/ss-screens.browser.spec.ts, with a reason.

export const DEFAULT_MAX_RATIO = 0.001;
export const HARD_MAX_RATIO = 0.005;

/**
 * The max ratio of differing pixels for one screen.
 * @param {string} key "<surface>/<Board>"
 * @param {Record<string, { maxRatio: number, reason: string }>} pinned
 * @param {string[]} registered every key of the registry (a pin for an unknown screen is a mistake)
 */
export function limitFor(key, pinned, registered) {
  for (const [name, pin] of Object.entries(pinned)) {
    if (!registered.includes(name))
      throw new Error(`PINNED has "${name}", which is not in the registry`);
    if (!pin.reason?.trim())
      throw new Error(`PINNED "${name}" needs a one-line reason`);
    if (!(pin.maxRatio > 0 && pin.maxRatio <= HARD_MAX_RATIO)) {
      throw new Error(
        `PINNED "${name}": maxRatio ${pin.maxRatio} must be above 0 and at most 0.5% (${HARD_MAX_RATIO})`,
      );
    }
  }
  return pinned[key]?.maxRatio ?? DEFAULT_MAX_RATIO;
}
