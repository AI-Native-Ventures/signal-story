import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Button,
  EmptyState,
  PageTitle,
  Spinner,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties } from "react";

// What Home shows while its figures load, when they could not be loaded, and when the role has no Home view. The admin frame
// stays so the nav is always there to leave by. Library parts and tokens only.

export type HomeStateProps = {
  state: "loading" | "failed" | "forbidden";
  /** "Try again" (failed only). */
  onRetry?: () => void;
};

const BODY: CSSProperties = {
  flex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: 320,
};

export function HomeState({ state, onRetry }: HomeStateProps) {
  return (
    <AdminShell nav={<AdminNav active="home" />}>
      <PageTitle surface="admin">{t("shells.adminNav.items.home")}</PageTitle>
      <div style={BODY} role="status" aria-live="polite">
        {state === "loading" ? (
          <>
            <Spinner />
            <VisuallyHidden>{t("home.state.loading")}</VisuallyHidden>
          </>
        ) : state === "forbidden" ? (
          <EmptyState icon="lock" title={t("home.state.notAllowed")} />
        ) : (
          <EmptyState
            icon="alert-triangle"
            title={t("home.state.failed")}
            action={
              <Button variant="secondary" size="admin-36" onClick={onRetry}>
                {t("home.state.retry")}
              </Button>
            }
          />
        )}
      </div>
    </AdminShell>
  );
}
