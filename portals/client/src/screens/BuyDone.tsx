import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StepMarker,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { BuyDoneStep, BuyDoneVm } from "./BuyDone.vm.ts";
import { formatRand } from "./money.ts";
import { CAPTION, LEDE, STEP_TITLE } from "./phoneText.ts";

/** Where "Back to home" goes. */
const HOME_HREF = "/home";

const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 12,
};
const STEPS: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: 20,
};
const STEP: CSSProperties = {
  display: "flex",
  gap: 14,
  alignItems: "flex-start",
};
const STEP_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
/** The tick is 28 wide and sits in the 32 wide slot of the numbers. */
const TICK_SLOT: CSSProperties = {
  flex: "none",
  margin: "0 2px",
  display: "flex",
};

const stateOf = (n: number, step: BuyDoneStep) =>
  n < step ? "done" : n === step ? "current" : "todo";

export type BuyDoneScreenProps = {
  vm: BuyDoneVm;
  /** "Back to home" calls this on a click. The router navigates (and prevents the page load) here. */
  onHome?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/BuyDone: the website is the owner's; what has happened and what is still to come. */
export function BuyDoneScreen({ vm, onHome }: BuyDoneScreenProps) {
  const rows = [
    {
      n: 2,
      id: "address",
      caption: t("client.buy-done.steps.address.caption"),
    },
    {
      n: 3,
      id: "cloudflare",
      caption: t("client.buy-done.steps.cloudflare.caption"),
    },
    { n: 4, id: "monthly", caption: vm.monthlyStopsLabel },
  ] as const;
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.businessName} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={HOME_HREF}
            onClick={onHome}
          >
            {t("client.buy-done.home")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={HEAD}>
        <CheckBadge size={64} decorative />
        <PageTitle surface="phone">{t("client.buy-done.title")}</PageTitle>
        <p style={LEDE}>
          {t("client.buy-done.lede", { amount: formatRand(vm.paidCents) })}
        </p>
      </div>
      <ol style={STEPS} aria-label={t("client.buy-done.stepsLabel")}>
        <li style={STEP}>
          <span style={TICK_SLOT}>
            <StepMarker state="done" />
          </span>
          <span style={STEP_TEXT}>
            <span style={STEP_TITLE}>
              {t("client.buy-done.steps.paid.title")}
            </span>
            <span style={CAPTION}>
              {t("client.buy-done.steps.paid.caption")}
            </span>
          </span>
        </li>
        {rows.map((row) => {
          const state = stateOf(row.n, vm.step);
          return (
            <li key={row.id} style={STEP}>
              {state === "done" ? (
                <span style={TICK_SLOT}>
                  <StepMarker state="done" />
                </span>
              ) : (
                <StepMarker state={state} n={row.n} />
              )}
              <span style={STEP_TEXT}>
                <span style={STEP_TITLE}>
                  {t(`client.buy-done.steps.${row.id}.title`)}
                </span>
                <span style={CAPTION}>{row.caption}</span>
              </span>
            </li>
          );
        })}
      </ol>
    </PhoneShell>
  );
}
