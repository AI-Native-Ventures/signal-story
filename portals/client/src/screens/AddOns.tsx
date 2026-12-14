import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { AddOnKind, AddOnsVm } from "./AddOns.vm.ts";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import { formatRand } from "./money.ts";
import { CAPTION, CARD_TITLE, PARAGRAPH_BOLD } from "./phoneText.ts";

/** The plan page the back arrow returns to. */
const BACK_HREF = "/billing";

const LIST: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: 16,
};
const CARD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: 12,
  padding: "14px 16px",
  borderRadius: "var(--ss-radius-16)",
  border: "var(--ss-border-choice)",
};
const TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: 2,
};
const TAG: CSSProperties = { alignSelf: "flex-start" };
const PRICE: CSSProperties = { ...PARAGRAPH_BOLD, marginTop: 2 };

export type AddOnsScreenProps = {
  vm: AddOnsVm;
  /** Add was pressed on an add-on that is not on the plan yet. The app opens the confirm screen for it. */
  onAdd?: (id: AddOnKind) => void;
  /** The back arrow, a link to My plan. A plain click calls this; the router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/AddOns: what else a plan can take, each with its price and an Add button. */
export function AddOnsScreen({ vm, onAdd, onBack, onTab }: AddOnsScreenProps) {
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={BACK_HREF}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      tabBar={<PlanTabBar active="plan" onNavigate={onTab} />}
    >
      <PageTitle surface="phone">{t("client.add-ons.title")}</PageTitle>
      <ul style={LIST}>
        {vm.addOns.map((row) => {
          const name = t(`client.add-ons.items.${row.id}.name`);
          return (
            <li key={row.id} style={CARD}>
              <div style={TEXT}>
                {row.foodOnly ? (
                  <span style={TAG}>
                    <Badge tone="attention">
                      {t("client.add-ons.foodOnly")}
                    </Badge>
                  </span>
                ) : null}
                <span style={CARD_TITLE}>{name}</span>
                <span style={CAPTION}>
                  {t(`client.add-ons.items.${row.id}.caption`)}
                </span>
                <span style={PRICE}>
                  {t("client.add-ons.perMonth", {
                    amount: formatRand(row.priceCents),
                  })}
                </span>
              </div>
              {row.bought ? null : (
                <div style={{ flex: "none" }}>
                  <Button
                    size="phone-44"
                    variant="secondary"
                    onClick={() => onAdd?.(row.id)}
                  >
                    {t("client.add-ons.add")}
                    <VisuallyHidden> {name}</VisuallyHidden>
                  </Button>
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </PhoneShell>
  );
}
