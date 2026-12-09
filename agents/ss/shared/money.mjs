// Money formatting shared by every agent pack. Whole cents in, board style out.

/** Format whole cents the way the boards do: R500, R1,500, R12.50. */
export function formatRand(cents) {
  const rand = Math.trunc(cents / 100);
  const rest = cents % 100;
  const grouped = String(rand).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return rest === 0 ? `R${grouped}` : `R${grouped}.${String(rest).padStart(2, "0")}`;
}
