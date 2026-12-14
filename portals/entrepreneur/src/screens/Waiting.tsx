import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { EntryTitle } from "./EntryTitle.tsx";
import type { WaitingVm } from "./Waiting.vm.ts";

// Two facts in a grey panel: a muted word at the left and the value at the right. The library has no phone fact row (the
// admin one draws hairlines the board does not), so the rows take the body type tokens.
const FACTS: CSSProperties = {
  margin: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const FACT: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
};
const LABEL: CSSProperties = { margin: 0, color: "var(--ss-color-muted)" };
const PLACE: CSSProperties = {
  margin: 0,
  textAlign: "right",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const VIA: CSSProperties = {
  margin: 0,
  textAlign: "right",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const BADGE_SLOT: CSSProperties = { display: "flex", alignSelf: "flex-start" };

export type WaitingScreenProps = {
  vm: WaitingVm;
  /** "Take me off the list" calls this. The screen asks nothing more: the owner of the view model decides what it does. */
  onLeave?: () => void;
};

/** entrepreneur/Waiting: you are good, we are full, your place in line, and a way off the list. */
export function WaitingScreen({ vm, onLeave }: WaitingScreenProps) {
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.name} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-44"
            variant="secondary"
            fullWidth
            onClick={() => onLeave?.()}
          >
            {t("entrepreneur.waiting.leave")}
          </Button>
        </StickyFooter>
      }
    >
      <EntryTitle
        gap={12}
        lead={
          <span style={BADGE_SLOT}>
            <Badge tone="attention">{t("entrepreneur.waiting.badge")}</Badge>
          </span>
        }
        title={t("entrepreneur.waiting.title")}
        lede={t("entrepreneur.waiting.lede", { position: vm.position })}
      />
      <Panel surface="phone">
        <dl style={FACTS}>
          <div style={FACT}>
            <dt style={LABEL}>{t("entrepreneur.waiting.place")}</dt>
            <dd style={PLACE}>{vm.position}</dd>
          </div>
          <div style={FACT}>
            <dt style={LABEL}>{t("entrepreneur.waiting.message")}</dt>
            <dd style={VIA}>{t("entrepreneur.waiting.via")}</dd>
          </div>
        </dl>
      </Panel>
    </PhoneShell>
  );
}
