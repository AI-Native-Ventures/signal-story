import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  ChoiceCardText,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  Spinner,
  StepMarker,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import type { PaidVm } from "./Paid.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 12,
};
// The board's lede is the larger 17 over 24 line (the phone lede role).
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};
// The big mark above the title: 64 wide and high, the tick (or the loading ring) centred in it.
const BIG_MARK: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: 64,
  height: 64,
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
// The finished step's badge is 28 in a 32 slot, so its words line up with the steps below it.
const DONE_SLOT: CSSProperties = {
  flex: "none",
  display: "flex",
  margin: "0 2px",
};
const NOTE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

export type PaidScreenProps = {
  vm: PaidVm;
  /** Set up my website address. The router calls `preventDefault()` for a plain left click and navigates. */
  onSetup?: (event: MouseEvent<HTMLElement>) => void;
  /** Do this later. Same rule as `onSetup`. */
  onLater?: (event: MouseEvent<HTMLElement>) => void;
};

function Step({
  marker,
  title,
  detail,
  busy,
}: {
  marker: ReactNode;
  title: string;
  detail: string;
  busy?: boolean;
}) {
  return (
    <li style={STEP} aria-busy={busy ? true : undefined}>
      {marker}
      <ChoiceCardText title={title} detail={detail} />
    </li>
  );
}

/** client/Paid: the owner is back from PayFast. What happens next, then set up the website address or leave it for later. */
export function PaidScreen({ vm, onSetup, onLater }: PaidScreenProps) {
  const waiting = vm.state === "waiting";
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.businessName} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={vm.domainHref}
            onClick={onSetup}
          >
            {t("client.paid.setup")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={vm.laterHref}
            onClick={onLater}
          >
            {t("client.paid.later")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <span style={BIG_MARK}>
          {waiting ? (
            <Spinner size="large" />
          ) : (
            <CheckBadge size={64} decorative />
          )}
        </span>
        <PageTitle surface="phone">
          {waiting ? t("client.paid.waiting.title") : t("client.paid.title")}
        </PageTitle>
        <p style={LEDE}>
          {waiting
            ? t("client.paid.waiting.lede")
            : t("client.paid.lede", { amount: vm.amount })}
        </p>
      </div>
      <ol style={STEPS} aria-label={t("client.paid.list")}>
        {waiting ? (
          <Step
            busy
            marker={
              <span style={DONE_SLOT}>
                <Spinner />
              </span>
            }
            title={t("client.paid.steps.confirming.title")}
            detail={t("client.paid.steps.confirming.detail")}
          />
        ) : (
          <Step
            marker={
              <span style={DONE_SLOT}>
                <StepMarker state="done" />
              </span>
            }
            title={t("client.paid.steps.received.title")}
            detail={t("client.paid.steps.received.detail")}
          />
        )}
        <Step
          marker={<StepMarker state="current" n={2} />}
          title={t("client.paid.steps.live.title")}
          detail={t("client.paid.steps.live.detail")}
        />
        <Step
          marker={<StepMarker state="todo" n={3} />}
          title={t("client.paid.steps.address.title")}
          detail={t("client.paid.steps.address.detail")}
        />
        <Step
          marker={<StepMarker state="todo" n={4} />}
          title={t("client.paid.steps.posts.title")}
          detail={t("client.paid.steps.posts.detail")}
        />
      </ol>
      <Panel surface="phone">
        <p style={NOTE}>{t("client.paid.note")}</p>
      </Panel>
    </PhoneShell>
  );
}
