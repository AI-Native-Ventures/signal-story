// Client portal screen harness. `/harness/?screen=client/<Board>` renders one registered screen with its view model
// loaded from ui-refs/fixtures/client/<Board>.json, at 390 x 844. The harness itself is shared with the desktop:
// tools/pixel/ss-harness.tsx. This file only says which registry and fixtures are the client portal's.
import { startHarness } from "../../../tools/pixel/ss-harness.tsx";
import { SCREENS } from "./registry.ts";

void startHarness({
  screens: SCREENS,
  registryFile: "portals/client/harness/registry.ts",
  fixtures: import.meta.glob<unknown>("../../../ui-refs/fixtures/client/*.json", {
    import: "default",
  }),
});
