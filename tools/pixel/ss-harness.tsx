// The browser screen harness every Signal Story surface shares (desktop: ss-harness.html, client portal: harness/index.html).
// `?screen=<surface>/<Board>` renders one registered screen with its view model loaded from
// ui-refs/fixtures/<surface>/<Board>.json, at the board's width. Only the library's CSS is loaded here: no Colony global
// CSS, no Tailwind. With no `screen` the page lists every registered screen.
// Each harness's own main.tsx passes its registry and a fixtures glob; everything else lives here once.
import { Component, type ComponentType, type ReactNode, StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../packages/ui/src/fonts.css";
import "../../packages/ui/src/tokens/tokens.css";
import { WIDTHS } from "./ss-widths.ts";
// Component styles. Components do not import their own CSS: whoever draws them loads the sheets.
import.meta.glob("../../packages/ui/src/**/*.css", { eager: true });

/** Loads a screen component. `vm: never` lets every screen's own VM type fit in one list; the harness casts the fixture. */
export type ScreenLoader = () => Promise<ComponentType<{ vm: never }>>;

export type HarnessOptions = {
  /** The registry: `<surface>/<Board>` to a loader. */
  screens: Record<string, ScreenLoader>;
  /** Where the registry lives, for the error message: `desktop/src/ss/harness/screens.ts`. */
  registryFile: string;
  /** `import.meta.glob("<...>/ui-refs/fixtures/*\/*.json", { import: "default" })` from the caller (a glob must be literal there). */
  fixtures: Record<string, () => Promise<unknown>>;
  /**
   * `fixture/<Name>` screens only the harness's own tests draw, with no view model and no board. Not listed on the index
   * page and not in the registry, so no pixel check runs on them.
   */
  fixtureScreens?: Record<string, ComponentType<{ vm: never }>>;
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

/**
 * A screen that throws while rendering (a missing t() key above all) must not unmount the page with nothing on it: the
 * check would wait for [data-screen] until its timeout and say nothing about why. This shows the error where the check
 * looks for it ([data-screen-error]), with the message of the error (it names the missing key).
 */
class ScreenErrorBoundary extends Component<
  { screenKey: string; children: ReactNode },
  { error: Error | null }
> {
  state: { error: Error | null } = { error: null };
  static getDerivedStateFromError(error: unknown) {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }
  render() {
    if (this.state.error)
      return (
        <Failure message={`Could not render "${this.props.screenKey}": ${this.state.error.message}`} />
      );
    return this.props.children;
  }
}

function Index({ keys }: { keys: string[] }) {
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
      {keys.map((key) => (
        <a key={key} href={`?screen=${encodeURIComponent(key)}`}>
          {key}
        </a>
      ))}
    </div>
  );
}

/** A glob key `../../../ui-refs/fixtures/client/Terms.json` as the registry key `client/Terms`. */
const fixtureKey = (globKey: string) =>
  globKey.replace(/^.*\/ui-refs\/fixtures\//, "").replace(/\.json$/, "");

async function load(
  { screens, registryFile, fixtures, fixtureScreens }: HarnessOptions,
  key: string,
): Promise<{ Screen: ComponentType<{ vm: never }>; vm: never } | string> {
  if (fixtureScreens && Object.hasOwn(fixtureScreens, key))
    return {
      Screen: fixtureScreens[key] as ComponentType<{ vm: never }>,
      vm: {} as never,
    };
  const loader = Object.hasOwn(screens, key) ? screens[key] : undefined;
  if (!loader)
    return `No screen "${key}" in ${registryFile}. Registered: ${Object.keys(screens).join(", ")}`;
  const byKey = new Map(
    Object.entries(fixtures).map(([k, v]) => [fixtureKey(k), v]),
  );
  const fixtureLoader = byKey.get(key);
  if (!fixtureLoader)
    return `No fixture ui-refs/fixtures/${key}.json for "${key}".`;
  const [Screen, vm] = await Promise.all([loader(), fixtureLoader()]);
  return { Screen, vm: vm as never };
}

export async function startHarness(options: HarnessOptions) {
  const root = createRoot(document.getElementById("root") as HTMLElement);
  const key = new URLSearchParams(window.location.search).get("screen");
  if (!key) {
    root.render(<Index keys={Object.keys(options.screens)} />);
    return;
  }
  await Promise.allSettled(FONTS.map((font) => document.fonts.load(font)));
  await document.fonts.ready;
  let loaded: Awaited<ReturnType<typeof load>>;
  try {
    loaded = await load(options, key);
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
      <ScreenErrorBoundary screenKey={key}>
        <div
          data-screen={key}
          style={{ width: WIDTHS[surface] ?? 1440, display: "flow-root" }}
        >
          <Screen vm={vm} />
        </div>
      </ScreenErrorBoundary>
    </StrictMode>,
  );
}
