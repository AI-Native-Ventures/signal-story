import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Checkbox,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useId, useState } from "react";
import type { AgreementVm } from "./Agreement.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
  alignItems: "flex-start",
};
const TICK_ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  alignItems: "center",
};
const TICK_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
// The board puts 8 between the tick row and the button, on top of the footer's own 4 on each side.
const SPACER: CSSProperties = { height: "var(--ss-space-8)" };

export type AgreementScreenProps = {
  vm: AgreementVm;
  /** The tick changed. The screen keeps the tick itself; this tells the app so it can keep it too. */
  onAgreeChange?: (agreed: boolean) => void;
  /** "Sign with a WhatsApp code" was pressed (only possible once the tick is on). */
  onSign?: (event: MouseEvent<HTMLElement>) => void;
  /** "Read the full agreement" was pressed. Without it the button is a plain link to `vm.fullHref`. */
  onReadFull?: (event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/Agreement: the agreement in plain lines, a tick, and the button that sends the signing code. */
export function AgreementScreen({
  vm,
  onAgreeChange,
  onSign,
  onReadFull,
}: AgreementScreenProps) {
  // The tick starts from the view model and follows it when the app hands over a new one.
  const [agreed, setAgreed] = useState(vm.agreed);
  const [seen, setSeen] = useState(vm.agreed);
  if (seen !== vm.agreed) {
    setSeen(vm.agreed);
    setAgreed(vm.agreed);
  }
  const boxId = useId();
  const textId = useId();
  const change = (next: boolean) => {
    setAgreed(next);
    onAgreeChange?.(next);
  };
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.name} />}
      footer={
        <StickyFooter>
          <div style={TICK_ROW}>
            <Checkbox
              surface="phone"
              id={boxId}
              checked={agreed}
              onChange={change}
              labelledBy={textId}
            />
            {/* A real label, so a tap on the words ticks the box too. */}
            <label id={textId} htmlFor={boxId} style={TICK_TEXT}>
              {t("entrepreneur.agreement.agree")}
            </label>
          </div>
          <div style={SPACER} aria-hidden="true" />
          <Button
            size="phone-56"
            variant="primary"
            disabled={!agreed}
            onClick={onSign}
          >
            {t("entrepreneur.agreement.sign")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <Badge tone="success">{t("entrepreneur.agreement.badge")}</Badge>
        <PageTitle surface="phone">
          {t("entrepreneur.agreement.title")}
        </PageTitle>
      </div>
      <TickList items={vm.lines.map((text, i) => ({ id: String(i), text }))} />
      <Button
        size="phone-text"
        variant="ghost"
        href={vm.fullHref}
        onClick={onReadFull}
      >
        {t("entrepreneur.agreement.readFull")}
      </Button>
    </PhoneShell>
  );
}
