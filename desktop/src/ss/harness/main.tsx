// Browser screen harness. `ss-harness.html?screen=<surface>/<Board>` renders one registered screen with its view model
// loaded from ui-refs/fixtures/<surface>/<Board>.json, at the board's width. The harness itself is shared with the client
// portal: tools/pixel/ss-harness.tsx. This file only says which registry and fixtures are the desktop's.
// `fixture/<Name>` is a screen only the harness's own tests draw (fixture-screens.tsx), with no view model.
import { startHarness } from "../../../../tools/pixel/ss-harness.tsx";
import { FIXTURE_SCREENS } from "./fixture-screens.tsx";
import { SCREENS } from "./screens.ts";

void startHarness({
  screens: SCREENS,
  fixtureScreens: FIXTURE_SCREENS,
  registryFile: "desktop/src/ss/harness/screens.ts",
  fixtures: import.meta.glob<unknown>("../../../../ui-refs/fixtures/*/*.json", {
    import: "default",
  }),
});
