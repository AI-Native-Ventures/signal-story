import { t } from "@signal-story/i18n";
import {
  AdminNav,
  type AdminNavId,
  AdminShell,
  Button,
  EmptyState,
  PageTitle,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";

// A place held for a section a later phase builds. Shown on canary builds only (desktop/src/ss/shell/holding.ts), so the
// team can click through the whole nav and see what is still to come. Library parts and tokens only.

export type HoldingProps = {
  /** The nav item whose page this holds. */
  section: AdminNavId;
  /** "Back to Home" was followed with a plain left click. */
  onHome?: (event: MouseEvent<HTMLElement>) => void;
};

const BODY: CSSProperties = {
  flex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: 320,
};

export function Holding({ section, onHome }: HoldingProps) {
  const name = t(`shells.adminNav.items.${section}`);
  return (
    <AdminShell nav={<AdminNav active={section} />}>
      <PageTitle surface="admin">
        {t("holding.title", { section: name })}
      </PageTitle>
      <div style={BODY}>
        <EmptyState
          icon="clock"
          title={t("holding.heading")}
          description={t("holding.body", { section: name })}
          action={
            <Button
              variant="secondary"
              size="admin-36"
              href="#home"
              onClick={onHome}
            >
              {t("holding.homeLink")}
            </Button>
          }
        />
      </div>
    </AdminShell>
  );
}
