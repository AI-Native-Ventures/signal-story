import { t } from "@signal-story/i18n";
import { Segmented } from "@signal-story/ui";

export type ClientTab = "earn" | "care";

export const CLIENT_TAB_PATHS: Record<ClientTab, string> = {
  earn: "/clients",
  care: "/clients/care",
};

/** The two tabs of My clients: the businesses she earns from and the ones she looks after, each with its count. */
export function ClientTabs({
  active,
  counts,
  onTab,
}: {
  active: ClientTab;
  counts: { earnFrom: number; lookAfter: number };
  /** Called with the tab picked. The wiring navigates to `CLIENT_TAB_PATHS[tab]`. */
  onTab?: (tab: ClientTab) => void;
}) {
  return (
    <Segmented
      surface="phone"
      label={t("entrepreneur.client-tabs.label")}
      value={active}
      onChange={(value) => onTab?.(value as ClientTab)}
      options={[
        {
          value: "earn",
          label: t("entrepreneur.client-tabs.earn", { count: counts.earnFrom }),
        },
        {
          value: "care",
          label: t("entrepreneur.client-tabs.care", {
            count: counts.lookAfter,
          }),
        },
      ]}
    />
  );
}
