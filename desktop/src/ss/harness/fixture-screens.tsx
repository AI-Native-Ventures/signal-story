// Fixture screens for the harness's own tests (tests/visual/ss-harness.browser.spec.ts). They are NOT in the screen
// registry (screens.ts), so no board pixel check runs on them; `ss-harness.html?screen=fixture/<Name>` renders one.
import { t } from "@signal-story/i18n";
import { AdminShell, Notice } from "@signal-story/ui";
import type { ComponentType } from "react";

/** The library Notice, tone attention: it carries a visually hidden lead word for screen readers. */
function NoticeAttention() {
  return (
    <Notice surface="admin" tone="attention" title="Payment is late">
      Check the card on file.
    </Notice>
  );
}

/** The library AdminShell: a frame that is `min-height: 100vh`. */
function FullHeightFrame() {
  return (
    <AdminShell nav={<nav aria-label="Fixture" style={{ width: 232 }} />}>
      <p>Frame</p>
    </AdminShell>
  );
}

/** Content taller than any board the tests use: the frame grows past the viewport, as a too long screen does. */
function TallContent() {
  return (
    <AdminShell nav={<nav aria-label="Fixture" style={{ width: 232 }} />}>
      <div style={{ height: 1200 }}>Tall</div>
    </AdminShell>
  );
}

/** A screen that asks t() for a key that does not exist: it throws while rendering, as a screen with a typo'd key does. */
function MissingKey() {
  return <p>{t("admin.fixture.not-a-real-key")}</p>;
}

export const FIXTURE_SCREENS: Record<string, ComponentType<{ vm: never }>> = {
  "fixture/FullHeightFrame": FullHeightFrame,
  "fixture/MissingKey": MissingKey,
  "fixture/NoticeAttention": NoticeAttention,
  "fixture/TallContent": TallContent,
};
