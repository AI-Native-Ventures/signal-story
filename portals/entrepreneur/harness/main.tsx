// Entrepreneur portal screen harness. `/harness/?screen=entrepreneur/<Board>` renders one registered screen with its
// view model loaded from ui-refs/fixtures/entrepreneur/<Board>.json, at 390 x 844. The harness itself is shared with the
// desktop and the client portal: tools/pixel/ss-harness.tsx. This file only says which registry and fixtures are the
// entrepreneur portal's.
import { startHarness } from "../../../tools/pixel/ss-harness.tsx";
import { FIXTURE_SCREENS } from "./fixture-screens.tsx";
import { SCREENS } from "./registry.ts";

void startHarness({
  screens: SCREENS,
  registryFile: "portals/entrepreneur/harness/registry.ts",
  fixtures: import.meta.glob<unknown>("../../../ui-refs/fixtures/entrepreneur/*.json", {
    import: "default",
  }),
  fixtureScreens: FIXTURE_SCREENS,
});
