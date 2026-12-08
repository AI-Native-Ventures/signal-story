import provinceAreaData from "./data/province-areas.json";
import { suburbsOf } from "./discoveryCityAreas";
import type { DiscoveryLocation } from "./discoveryLocation";

/**
 * Offline province town lists with approximate points. The points let towns
 * that already have city-area data reuse the exact city suburb resolver.
 */

type ProvinceAreaEntry = {
  name: string;
  latitude: number;
  longitude: number;
};

type ProvinceEntry = {
  name: string;
  areas: ProvinceAreaEntry[];
};

const PROVINCES: readonly ProvinceEntry[] = (
  provinceAreaData as { provinces: ProvinceEntry[] }
).provinces;

function nameKey(value: string): string {
  return value
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLocaleLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();
}

function firstPart(label: string): string {
  return label.split(",")[0]?.trim() ?? "";
}

function areaPlace(
  province: ProvinceEntry,
  area: ProvinceAreaEntry,
): DiscoveryLocation {
  return {
    label: `${area.name}, ${province.name}, South Africa`,
    latitude: area.latitude,
    longitude: area.longitude,
    countryCode: "ZA",
    region: province.name,
    kind: "city",
    boundingBox: null,
  };
}

/** The South African province represented by an exact geocoded region result. */
export function provinceFor(
  place: DiscoveryLocation | null | undefined,
): ProvinceEntry | null {
  if (place?.kind !== "region") return null;
  if (place.countryCode !== "ZA") return null;
  const name = nameKey(firstPart(place.label));
  if (!name) return null;
  return PROVINCES.find((province) => nameKey(province.name) === name) ?? null;
}

/**
 * In-place searches for a South African province: its main towns first, then
 * each listed town's existing city areas. All queries stay inside the chosen
 * province. Exact town names are searched once even when a city area's list
 * also contains that town.
 */
export function provinceAreasOf(
  place: DiscoveryLocation | null | undefined,
): DiscoveryLocation[] {
  const province = provinceFor(place);
  if (!province) return [];

  const topLevelNames = new Set(
    province.areas.map((area) => nameKey(area.name)),
  );
  const seenNames = new Set<string>();
  const places: DiscoveryLocation[] = [];
  for (const area of province.areas) {
    const city = areaPlace(province, area);
    const key = nameKey(area.name);
    if (seenNames.has(key)) continue;
    seenNames.add(key);
    places.push(city);

    for (const suburb of suburbsOf(city)) {
      const suburbName = nameKey(firstPart(suburb.label));
      if (topLevelNames.has(suburbName) || seenNames.has(suburbName)) continue;
      seenNames.add(suburbName);
      places.push(suburb);
    }
  }
  return places;
}
