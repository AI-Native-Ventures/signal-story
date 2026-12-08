import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../src/fonts.css";
import "../src/tokens/tokens.css";
import "./gallery.css";
import type { Story } from "./types.ts";
// Component styles. Components do not import their own CSS: the story files are also loaded by Node (the
// Playwright specs read ids and refs from them), and Node cannot import .css.
import.meta.glob("../src/**/*.css", { eager: true });

const modules = import.meta.glob<{ stories: Story[] }>("./stories/*.stories.tsx", { eager: true });
const stories = Object.values(modules).flatMap((m) => m.stories);

// Load every face the app uses before the first render, so a screenshot never draws the fallback font.
// A missing file does not stop the render: the visual test then fails with "font not loaded".
const FONTS = ['400 16px "DM Sans"', '500 16px "DM Sans"', '600 16px "DM Sans"', '700 16px "DM Sans"', '600 16px "Poppins"'];

function Index() {
  return (
    <div className="gallery-index">
      {stories.map((s) => (
        <a key={s.id} href={`#${s.id}`}>
          {s.id}
        </a>
      ))}
    </div>
  );
}

/** The family of a story: the first segment of its id (`buttons-variant-primary` is `buttons`). */
const familyOf = (id: string) => id.split("-")[0] ?? "";

/**
 * `/#family=<name>`: every story of one family on one page, for the proof screenshots (tools/proof). Each story keeps its
 * own width; one wider than the window is scaled down to fit (CSS zoom) so the page never scrolls sideways. Looking only:
 * the tests open one story per URL and never use this view.
 */
function FamilyView({ family }: { family: string }) {
  const available = window.innerWidth - 32;
  const members = stories.filter((s) => familyOf(s.id) === family);
  return (
    <div className="gallery-family" data-family={family}>
      <h1>
        {family} ({members.length} stories)
      </h1>
      <div className="gallery-family-grid">
        {members.map((s) => (
          <figure key={s.id} className="gallery-family-item" data-family-story={s.id}>
            <figcaption>{s.id}</figcaption>
            <div style={s.width > available ? { zoom: available / s.width } : undefined}>
              <StoryView story={s} />
            </div>
          </figure>
        ))}
      </div>
    </div>
  );
}

function StoryView({ story }: { story: Story }) {
  return (
    <div data-story={story.id} style={{ width: story.width, background: story.background }}>
      {story.render()}
    </div>
  );
}

async function main() {
  await Promise.allSettled(FONTS.map((font) => document.fonts.load(font)));
  await document.fonts.ready;
  const id = decodeURIComponent(window.location.hash.slice(1));
  const story = stories.find((s) => s.id === id);
  // The page behind the story is the board's colour too: a pressed control moves 1px down and must not
  // leave the story's box onto white when it sits on a dark bar.
  if (story) document.body.style.background = story.background;
  const root = createRoot(document.getElementById("root") as HTMLElement);
  const family = id.startsWith("family=") ? id.slice("family=".length) : "";
  const view = story ? <StoryView story={story} /> : family ? <FamilyView family={family} /> : <Index />;
  root.render(<StrictMode>{view}</StrictMode>);
}

window.addEventListener("hashchange", () => window.location.reload());
void main();
