import { t } from "@signal-story/i18n";
import { EmptyState } from "@signal-story/ui";
import type { CSSProperties } from "react";

const PAGE: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  boxSizing: "border-box",
  minHeight: "100vh",
  padding: "var(--ss-space-32)",
  background: "var(--ss-color-page)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};

/**
 * What a computer page draws while the app has no computer services yet (`useAppComputerServices()` is `undefined` until
 * P1-T14b builds them): plain words that say so, instead of a blank page.
 */
export function ServicesWaiting() {
  return (
    <main style={PAGE} data-testid="ss-services-waiting">
      <EmptyState
        icon="clock"
        title={t("firstRun.waiting.title")}
        description={t("firstRun.waiting.body")}
      />
    </main>
  );
}
