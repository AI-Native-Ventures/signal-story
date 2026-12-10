// Rand amounts for the money screens. Money is whole cents (an integer number here, since a view model is JSON); nothing in this
// file divides by 100 into a fraction: rand and cents are read apart with integer remainders.

/** 2750000 as "R27,500", 48333 as "R483.33", -5000 as "-R50". Cents show only when there are some. */
export function formatRand(cents: number): string {
  const negative = cents < 0;
  const abs = Math.abs(cents);
  const rand = (abs - (abs % 100)) / 100;
  const rest = abs % 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const text =
    rest === 0 ? `R${grouped}` : `R${grouped}.${String(rest).padStart(2, "0")}`;
  return negative ? `-${text}` : text;
}

/** A signed amount as the waterfall draws it: "+R5,500", "-R500". Zero has no sign. */
export function formatRandSigned(cents: number): string {
  if (cents === 0) return formatRand(0);
  return cents > 0 ? `+${formatRand(cents)}` : formatRand(cents);
}

/**
 * The short value over a chart bar: 200000 as "R2k", 550000 as "R5.5k", 2750000 as "R27.5k", 150000000 as "R1.5m". Under
 * R1,000 it is the whole amount ("R950"). One decimal at most, never rounded up into the next unit.
 */
export function formatRandCompact(cents: number): string {
  const rand = (cents - (cents % 100)) / 100;
  const unit = (size: number, letter: string) => {
    const whole = (rand - (rand % size)) / size;
    const tenth = ((rand % size) - ((rand % size) % (size / 10))) / (size / 10);
    return tenth === 0 ? `R${whole}${letter}` : `R${whole}.${tenth}${letter}`;
  };
  if (rand >= 1_000_000) return unit(1_000_000, "m");
  if (rand >= 1_000) return unit(1_000, "k");
  return formatRand(cents);
}

/** A share of a whole, as a whole percent rounded half up, from integers only. A zero whole is 0. */
export function percentOf(part: number, whole: number): number {
  if (whole <= 0) return 0;
  return Math.floor((part * 100 * 2 + whole) / (whole * 2));
}
