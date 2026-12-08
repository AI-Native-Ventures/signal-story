import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../src/fonts.css";
import "../src/tokens/tokens.css";
import "./gallery.css";
import type { Story } from "./types.ts";
import.meta.glob("../src/**/*.css", { eager: true });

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
  root.render(<StrictMode>{story ? <StoryView story={story} /> : <Index />}</StrictMode>);
}

window.addEventListener("hashchange", () => window.location.reload());
void main();
