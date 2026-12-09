// Browser screen harness. `ss-harness.html?screen=<surface>/<Board>` renders one registered screen with its view model
// loaded from ui-refs/fixtures/<surface>/<Board>.json, at the board's width. Only the library's CSS is loaded here:
// no Colony global CSS, no Tailwind. With no `screen` the page lists every registered screen.
import { type ComponentType, StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../../../packages/ui/src/fonts.css";
import "../../../../packages/ui/src/tokens/tokens.css";
import { FIXTURE_SCREENS } from "./fixture-screens.tsx";
import { SCREENS } from "./screens.ts";
// Component styles. Components do not import their own CSS: whoever draws them loads the sheets.
import.meta.glob("../../../../packages/ui/src/**/*.css", { eager: true });

const fixtures = import.meta.glob<unknown>(
  "../../../../ui-refs/fixtures/*/*.json",
  { import: "default" },
);

/** Admin boards are 1440 wide, phone boards (client, entrepreneur) 390. */
const WIDTHS: Record<string, number> = {
  admin: 1440,
  client: 390,
  entrepreneur: 390,
};

// Load every face the app uses before the first render, so a screenshot never draws the fallback font.
const FONTS = [
  '400 16px "DM Sans"',
  '500 16px "DM Sans"',
  '600 16px "DM Sans"',
  '700 16px "DM Sans"',
  '600 16px "Poppins"',
];

function Failure({ message }: { message: string }) {
  console.error(message);
  return (
    <pre
      data-screen-error=""
      style={{ margin: 16, color: "#8E1B1B", whiteSpace: "pre-wrap" }}
    >
      {message}
    </pre>
  );
}

function Index() {
  return (
    <div
      style={{
        padding: 24,
        display: "flex",
        flexDirection: "column",
        gap: 8,
        fontFamily: "system-ui, sans-serif",
      }}
    >
      {Object.keys(SCREENS).map((key) => (
        <a key={key} href={`?screen=${encodeURIComponent(key)}`}>
          {key}
        </a>
      ))}
    </div>
  );
}

async function load(
  key: string,
): Promise<{ Screen: ComponentType<{ vm: never }>; vm: never } | string> {
  // `fixture/<Name>`: a screen only the harness's own tests draw (fixture-screens.tsx), with no view model.
  if (Object.hasOwn(FIXTURE_SCREENS, key))
    return {
      Screen: FIXTURE_SCREENS[key] as ComponentType<{ vm: never }>,
      vm: {} as never,
    };
  const loader = Object.hasOwn(SCREENS, key) ? SCREENS[key] : undefined;
  if (!loader)
    return `No screen "${key}" in desktop/src/ss/harness/screens.ts. Registered: ${Object.keys(SCREENS).join(", ")}`;
  const fixtureLoader = fixtures[`../../../../ui-refs/fixtures/${key}.json`];
  if (!fixtureLoader)
    return `No fixture ui-refs/fixtures/${key}.json for "${key}".`;
  const [Screen, vm] = await Promise.all([loader(), fixtureLoader()]);
  return { Screen, vm: vm as never };
}

async function main() {
  const root = createRoot(document.getElementById("root") as HTMLElement);
  const key = new URLSearchParams(window.location.search).get("screen");
  if (!key) {
    root.render(<Index />);
    return;
  }
  await Promise.allSettled(FONTS.map((font) => document.fonts.load(font)));
  await document.fonts.ready;
  let loaded: Awaited<ReturnType<typeof load>>;
  try {
    loaded = await load(key);
  } catch (error) {
    loaded = `Could not load "${key}": ${error instanceof Error ? error.message : String(error)}`;
  }
  if (typeof loaded === "string") {
    root.render(<Failure message={loaded} />);
    return;
  }
  const { Screen, vm } = loaded;
  const surface = key.split("/")[0] ?? "";
  root.render(
    <StrictMode>
      <div
        data-screen={key}
        style={{ width: WIDTHS[surface] ?? 1440, display: "flow-root" }}
      >
        <Screen vm={vm} />
      </div>
    </StrictMode>,
  );
}

void main();
