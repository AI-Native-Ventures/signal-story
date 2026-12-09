// Generates fit_vectors.json by running Colony's real outreachFitScore.ts.
// Run once from the repo root:
//   ./bin/node crates/buzz-core/src/ss/gen_fit_vectors.mjs
// Source of truth: desktop/src/features/discovery/outreachFitScore.ts
// (also at git 8e32386 if that folder is later removed:
//  git show 8e32386:desktop/src/features/discovery/outreachFitScore.ts).
// To regenerate after the folder is gone, extract that file to a temp dir
// and pass its path as the first argument.
import { writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const tsPath = resolve(
  process.argv[2] ??
    join(here, "../../../../desktop/src/features/discovery/outreachFitScore.ts"),
);
const { calculateOutreachFitScore } = await import(pathToFileURL(tsPath).href);

const ALL = [
  "NO_WEBSITE", "SITE_DOWN", "NO_HTTPS", "NOT_MOBILE_FRIENDLY",
  "NO_ONLINE_BOOKING", "NO_WHATSAPP_LINK", "HAS_WHATSAPP_LINK", "RUNNING_ADS",
  "STALE_SITE", "SITE_BUILDER", "INCUMBENT_BUILDER", "SOCIAL_LINKS", "PUBLIC_EMAIL",
];
const obs = (signal, confidence = 1, state = "observed") => ({ signal, state, confidence });

// name, rating_hundredths, review_count, observations
const cases = [
  ["bravo_upholstery_maps_only", 460, 38, []],
  ["maps_top_bands", 450, 50, []],
  ["maps_second_bands", 400, 20, []],
  ["maps_third_bands", 350, 5, []],
  ["maps_fourth_band_no_reviews", 300, 4, []],
  ["maps_below_all_bands", 299, 0, []],
  ["maps_unknown", null, null, []],
  ["rating_tie_rounds_up_425", 425, 1, []],
  ["rating_label_435", 435, 2, []],
  ["no_website_full", 380, 12, [obs("NO_WEBSITE", 1)]],
  ["no_website_half_confidence", null, null, [obs("NO_WEBSITE", 0.5)]],
  ["whatsapp_link_seven_tenths", 410, 22, [obs("NO_WHATSAPP_LINK", 0.7)]],
  ["zero_weight_signals", null, null, [obs("HAS_WHATSAPP_LINK", 1), obs("PUBLIC_EMAIL", 1)]],
  ["confidence_above_one_is_clamped", null, null, [obs("SITE_DOWN", 2)]],
  ["confidence_below_zero_scores_nothing", null, null, [obs("NO_WEBSITE", -1)]],
  ["duplicate_signal_counts_once", null, null, [obs("NO_HTTPS", 1), obs("NO_HTTPS", 1)]],
  ["rounding_points", null, null, [obs("NOT_MOBILE_FRIENDLY", 0.7), obs("STALE_SITE", 0.45), obs("SITE_BUILDER", 0.5)]],
  ["not_checked_means_no_score", 460, 58, [obs("NO_WEBSITE", 1), obs("SITE_DOWN", 0, "not_checked")]],
  ["all_signals_cap_at_100", 460, 58, ALL.map((s) => obs(s, 1))],
  ["mixed_site_with_ads", 370, 9, [obs("NO_ONLINE_BOOKING", 0.9), obs("RUNNING_ADS", 1), obs("SOCIAL_LINKS", 0.6)]],
];

const vectors = cases.map(([name, rating, reviews, observations]) => {
  const expected = calculateOutreachFitScore(
    { ratingHundredths: rating, reviewCount: reviews, category: null, city: null },
    {
      schemaVersion: 1, leadId: "x", runId: "x",
      checkedSignals: observations.map((o) => o.signal),
      observations: observations.map((o) => ({
        ...o, value: null, evidenceUrls: [], observedAt: 0, runId: "x",
        notCheckedReason: null, personalData: false,
      })),
      checkedAt: 0, sourceActionEventId: "x",
    },
  );
  return {
    name,
    input: { rating_hundredths: rating, review_count: reviews, observations },
    expected: expected && {
      score: expected.score,
      parts: expected.parts.map((p) => ({
        key: p.key, label: p.label, points: p.points,
        maximum_points: p.maximumPoints,
        ...(p.confidence === undefined ? {} : { confidence: p.confidence }),
      })),
    },
  };
});
if (vectors.length !== 20) throw new Error(`expected 20 vectors, got ${vectors.length}`);
writeFileSync(join(here, "fit_vectors.json"), JSON.stringify(vectors, null, 2) + "\n");
console.log(`wrote ${vectors.length} vectors`);
