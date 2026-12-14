import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { formatRand } from "./callMoney.ts";
import { monthLong } from "./callTime.ts";
import type { WonVm } from "./Won.vm.ts";

const CENTRE: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "var(--ss-space-16)",
  textAlign: "center",
};
const WHO: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  color: "var(--ss-color-muted)",
};
const AMOUNT: CSSProperties = {
  fontSize: "var(--ss-type-display-size)",
  lineHeight: "var(--ss-type-display-line-height)",
  fontWeight: "var(--ss-type-display-weight)",
  letterSpacing: "var(--ss-type-display-tracking)",
};
const LINE: CSSProperties = {
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
};

export type WonScreenProps = {
  vm: WonVm;
  /** "See my earnings" and "Back to my calls" call this with their address on a click. Without it they are plain links. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/Won: one client paid, what it adds each month, and where the month stands. */
export function WonScreen({ vm, onNavigate }: WonScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);
  return (
    <PhoneShell
      topBar={<PhoneTopBar />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={vm.earningsHref}
            onClick={go(vm.earningsHref)}
          >
            {t("entrepreneur.won.earnings")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={vm.callsHref}
            onClick={go(vm.callsHref)}
          >
            {t("entrepreneur.won.back")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={CENTRE}>
        <CheckBadge size={64} decorative />
        <span style={WHO}>
          {t("entrepreneur.won.paid", { business: vm.business })}
        </span>
        <span style={AMOUNT}>
          {t("entrepreneur.won.amount", { amount: formatRand(vm.earnCents) })}
        </span>
        <span style={LINE}>
          {t("entrepreneur.won.line", {
            total: formatRand(vm.monthSoFarCents),
            month: monthLong(vm.now),
          })}
        </span>
      </div>
    </PhoneShell>
  );
}
