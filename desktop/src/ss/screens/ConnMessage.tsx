import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Breadcrumb,
  Notice,
  PageTitle,
} from "@signal-story/ui";

// A connection page that has nothing to draw yet: could not load, or the account is not connected. While it loads the
// page draws nothing, so there is no flash of an empty frame.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export function ConnMessage({
  title,
  message,
}: {
  title: string;
  message: string;
}) {
  return (
    <AdminShell nav={<AdminNav active="settings" />}>
      <Breadcrumb
        items={[
          { label: t("connDetail.breadcrumb.settings"), href: "#settings" },
          {
            label: t("connDetail.breadcrumb.connections"),
            href: "#settings-connections",
          },
        ]}
      />
      <PageTitle surface="admin">{title}</PageTitle>
      <Notice surface="admin" tone="attention">
        {message}
      </Notice>
    </AdminShell>
  );
}
