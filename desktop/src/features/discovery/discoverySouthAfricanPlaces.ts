import placeData from "./data/south-african-places.json";
import type { DiscoveryLocation } from "./discoveryLocation";

type PlaceRecord = [
  name: string,
  latitudeMilli: number,
  longitudeMilli: number,
  provinceIndex: number,
];
type PlaceData = { regions: string[]; places: PlaceRecord[] };

/**
 * South African populated places from GeoNames. Coordinates are stored as
 * integer millidegrees so the bundled asset stays below 400 KB.
 */
export const southAfricanPlaces: readonly DiscoveryLocation[] = (
  placeData as PlaceData
).places.flatMap(([name, latitudeMilli, longitudeMilli, provinceIndex]) => {
  const region = (placeData as PlaceData).regions[provinceIndex];
  if (!name || !region) return [];
  return [
    {
      label: `${name}, ${region}, South Africa`,
      latitude: latitudeMilli / 1000,
      longitude: longitudeMilli / 1000,
      countryCode: "ZA",
      region,
      kind: "suburb",
      boundingBox: null,
    },
  ];
});
