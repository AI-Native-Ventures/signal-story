// Fixture screens for the harness's own self-test (tests/visual/harness.spec.ts). They are NOT in the screen registry
// (registry.ts), so no board pixel check runs on them; `/harness/?screen=fixture/<Name>` renders one. Deliberately plain
// boxes with literal values: they exist to prove the pixel check, not to be a screen.
import type { CSSProperties, ComponentType } from "react";

const PAGE: CSSProperties = { width: 390, height: 200, background: "#f4f1ea", position: "relative" };
const TITLE: CSSProperties = { position: "absolute", left: 24, top: 24, width: 200, height: 24, background: "#1d2b24" };
const BUTTON: CSSProperties = {
  position: "absolute",
  left: 24,
  top: 120,
  width: 120,
  height: 44,
  background: "#0b6b4f",
  borderRadius: 8,
};

/** The self-test screen. Its board is tests/visual/fixtures/entrepreneur/Frame.html, drawn with the same numbers. */
function Frame() {
  return (
    <div style={PAGE}>
      <div style={TITLE} />
      <div style={BUTTON} />
    </div>
  );
}

/** The same screen with its button moved 2px to the right: the pixel check must fail on it. */
function FrameMoved() {
  return (
    <div style={PAGE}>
      <div style={TITLE} />
      <div style={{ ...BUTTON, left: 26 }} />
    </div>
  );
}

export const FIXTURE_SCREENS: Record<string, ComponentType<{ vm: never }>> = {
  "fixture/Frame": Frame,
  "fixture/FrameMoved": FrameMoved,
};
