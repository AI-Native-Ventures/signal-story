import type { DiscoveryLocation } from "./discoveryLocation";

/** Caps memory used by the derived nearest-place orderings. */
export const MAX_CACHED_NEARBY_AREA_SELECTIONS = 16;

const nearbyAreasBySelection = new Map<
  DiscoveryLocation,
  readonly DiscoveryLocation[]
>();

export function cachedNearbyAreas(
  selection: DiscoveryLocation,
): readonly DiscoveryLocation[] | null {
  const areas = nearbyAreasBySelection.get(selection);
  if (!areas) return null;
  nearbyAreasBySelection.delete(selection);
  nearbyAreasBySelection.set(selection, areas);
  return areas;
}

export function cacheNearbyAreas(
  selection: DiscoveryLocation,
  areas: readonly DiscoveryLocation[],
): void {
  nearbyAreasBySelection.delete(selection);
  nearbyAreasBySelection.set(selection, areas);
  while (nearbyAreasBySelection.size > MAX_CACHED_NEARBY_AREA_SELECTIONS) {
    const oldest = nearbyAreasBySelection.keys().next().value;
    if (!oldest) return;
    nearbyAreasBySelection.delete(oldest);
  }
}

/** Drops derived ordering when the active community changes. */
export function resetDiscoveryNearbyAreaCache(): void {
  nearbyAreasBySelection.clear();
}
