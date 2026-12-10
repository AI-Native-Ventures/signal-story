import { t } from "@signal-story/i18n";
import { Brand, Button, Card, PageTitle } from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useSignInState } from "./ssSession.ts";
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

const BODY: CSSProperties = {
  margin: "0 0 var(--ss-space-16)",
  lineHeight: 1.5,
};

/**
 * Shown when the relay could not be asked who this computer is. It says why, retries by itself a few times with a
 * growing wait (see `RETRY_WAITS_MS`), then stops and says so; "Try again" is always there, so nobody is stranded.
 * No canvas board covers this page: it is a Card like the sign-in card, one message and one button.
 */
export function UnreachablePage() {
  const { state, flow } = useSignInState();
  const problem = state.retry?.problem ?? "offline";
  const phase = state.retry?.phase ?? "waiting";
  return (
    <main style={PAGE} data-testid="ss-unreachable">
      <div style={{ maxWidth: 400, width: "100%" }}>
        <Card variant="auth">
          <Brand />
          <PageTitle surface="admin">{t("signIn.unreachable.title")}</PageTitle>
          <p style={BODY} role="status">
            {t(`signIn.unreachable.${problem}`)}{" "}
            {t(`signIn.unreachable.${phase}`)}
          </p>
          <Button
            size="admin-40"
            loading={phase === "trying"}
            onClick={() => void flow.tryAgain()}
          >
            {t("signIn.unreachable.tryAgain")}
          </Button>
        </Card>
      </div>
    </main>
  );
}
