import { t } from "@signal-story/i18n";
import { Brand, Card, PageTitle } from "@signal-story/ui";
import type { CSSProperties } from "react";
import "./ssStyles.ts";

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
 * "Set up this computer": where a signed-in computer with no computer row lands. Only the heading is here. The
 * setup steps on the FirstRun board (name the computer, pick the builds folder, check connections, start the agents)
 * and the computer row they create belong to the computers task; until it lands the page stays this short.
 */
export function FirstRunPage() {
  return (
    <main style={PAGE} data-testid="ss-first-run">
      <div style={{ maxWidth: 400, width: "100%" }}>
        <Card variant="auth">
          <Brand />
          <PageTitle surface="admin">{t("firstRun.title")}</PageTitle>
        </Card>
      </div>
    </main>
  );
}
