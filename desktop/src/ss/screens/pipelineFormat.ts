// How the Pipeline screen writes numbers: thousands with a comma ("1,020"), rand with an R ("R26,500"), percent with one
// decimal where the board has one ("5.8%"). Plain functions, so every figure on the page is written the same way.

/** 1020 -> "1,020". */
export function count(n: number): string {
  return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}

/** 26500 -> "R26,500". */
export function rand(n: number): string {
  return `R${count(n)}`;
}

/** 5.8 -> "5.8%". */
export function percentOneDecimal(n: number): string {
  return `${n.toFixed(1)}%`;
}

/** The heat tone of a cohort cell: the share still paying, in the four tones the library draws (21, 30, 49, 67). */
export function heatLevel(percent: number): 21 | 30 | 49 | 67 {
  if (percent >= 100) return 67;
  if (percent >= 90) return 49;
  if (percent >= 80) return 30;
  return 21;
}
