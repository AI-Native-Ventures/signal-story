import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  Modal,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  VisuallyHidden,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type { CancelChoice, CancelVm } from "./Cancel.vm.ts";
import { formatRand } from "./money.ts";
import { useChoice } from "./phoneState.ts";
import { LEDE, PARAGRAPH, TITLE_BLOCK } from "./phoneText.ts";

/** Where the back arrow goes (the plan page) and where "Talk to us first" goes (the call-back request). */
const BACK_HREF = "/billing";
const TALK_HREF = "/call-back";

const CHOICES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
  border: 0,
  margin: 0,
  padding: 0,
  minWidth: 0,
};
const PRICE: CSSProperties = {
  flex: "none",
  fontSize: "var(--ss-type-phone-strong-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  color: "var(--ss-color-ink)",
};
const SHEET: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 16,
};

export type CancelScreenProps = {
  vm: CancelVm;
  /** The owner picked one of the three choices. */
  onChoose?: (choice: CancelChoice) => void;
  /**
   * Continue was pressed with "Keep my plan" or "Buy my website" picked: the app goes on (back to the plan, or to the
   * buy page). For "Cancel and take it down" it is called only after the owner confirms in the sheet (gap G2).
   */
  onContinue?: (choice: CancelChoice) => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** "Talk to us first" calls this on a click. */
  onTalk?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/Cancel: keep the plan, buy the website, or cancel and take it down (with a confirm that names the end date). */
export function CancelScreen({
  vm,
  onChoose,
  onContinue,
  onBack,
  onTalk,
}: CancelScreenProps) {
  const [choice, choose] = useChoice<CancelChoice>(vm.choice);
  const [confirming, setConfirming] = useState(false);
  const pick = (next: CancelChoice) => {
    choose(next);
    onChoose?.(next);
  };
  const next = () => {
    if (choice === "cancel") setConfirming(true);
    else onContinue?.(choice);
  };
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={BACK_HREF}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      footer={
        <StickyFooter>
          <Button size="phone-56" variant="primary" onClick={next}>
            {t("client.cancel.continue")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={TALK_HREF}
            onClick={onTalk}
          >
            {t("client.cancel.talk")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.cancel.title")}</PageTitle>
        <p style={LEDE}>{t("client.cancel.lede")}</p>
      </div>
      <fieldset style={CHOICES}>
        <legend>
          <VisuallyHidden>{t("client.cancel.choicesLabel")}</VisuallyHidden>
        </legend>
        <ChoiceCard selected={choice === "keep"} onChange={() => pick("keep")}>
          <ChoiceCardText
            title={t("client.cancel.choices.keep.title")}
            detail={t("client.cancel.choices.keep.detail")}
          />
        </ChoiceCard>
        <ChoiceCard selected={choice === "buy"} onChange={() => pick("buy")}>
          <ChoiceCardText
            title={t("client.cancel.choices.buy.title")}
            detail={t("client.cancel.choices.buy.detail")}
          />
          <span style={PRICE}>{formatRand(vm.buyPriceCents)}</span>
        </ChoiceCard>
        <ChoiceCard
          selected={choice === "cancel"}
          onChange={() => pick("cancel")}
        >
          <ChoiceCardText
            title={t("client.cancel.choices.cancel.title")}
            detail={t("client.cancel.choices.cancel.detail")}
          />
        </ChoiceCard>
      </fieldset>
      <Panel surface="phone">
        <p style={PARAGRAPH}>{t("client.cancel.note")}</p>
      </Panel>
      <Modal
        surface="phone"
        open={confirming}
        title={t("client.cancel.confirm.title")}
        onClose={() => setConfirming(false)}
      >
        <div style={SHEET}>
          <p style={PARAGRAPH}>
            {t("client.cancel.confirm.body", { date: vm.endDateLabel })}
          </p>
          <p style={PARAGRAPH}>{t("client.cancel.note")}</p>
          <Button
            size="phone-56"
            variant="primary"
            onClick={() => setConfirming(false)}
          >
            {t("client.cancel.confirm.keep")}
          </Button>
          <Button
            size="phone-56"
            variant="secondary"
            fullWidth
            onClick={() => {
              setConfirming(false);
              onContinue?.("cancel");
            }}
          >
            {t("client.cancel.confirm.yes")}
          </Button>
        </div>
      </Modal>
    </PhoneShell>
  );
}
