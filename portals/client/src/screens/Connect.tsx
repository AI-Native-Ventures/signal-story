import { t } from "@signal-story/i18n";
import {
  Button,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StepMarker,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { ConnectStep, ConnectVm } from "./Connect.vm.ts";
import {
  CAPTION,
  LEDE,
  PARAGRAPH,
  STEP_TITLE,
  TITLE_BLOCK,
} from "./phoneText.ts";

/** Where the back arrow goes (the add-ons list) and where "Stuck? Talk to us" goes (the call-back request). */
const BACK_HREF = "/add-ons";
const TALK_HREF = "/call-back";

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

const STEP_IDS = ["open", "access", "done"] as const;

export type ConnectScreenProps = {
  vm: ConnectVm;
  /** Show me how was pressed: the app starts the guided taps. */
  onShowHow?: () => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** "Stuck? Talk to us" calls this on a click. */
  onTalk?: (event: MouseEvent<HTMLElement>) => void;
};

const stateOf = (n: ConnectStep, step: ConnectStep) =>
  n < step ? "done" : n === step ? "current" : "todo";

/** client/Connect: the three steps that give Signal Story access to the Facebook page, with a way to be shown or to ask. */
export function ConnectScreen({
  vm,
  onShowHow,
  onBack,
  onTalk,
}: ConnectScreenProps) {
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
          <Button
            size="phone-56"
            variant="primary"
            onClick={() => onShowHow?.()}
          >
            {t("client.connect.showMe")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={TALK_HREF}
            onClick={onTalk}
          >
            {t("client.connect.talk")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.connect.title")}</PageTitle>
        <p style={LEDE}>{t("client.connect.lede")}</p>
      </div>
      <ol style={STEPS} aria-label={t("client.connect.stepsLabel")}>
        {STEP_IDS.map((id, index) => {
          const n = (index + 1) as ConnectStep;
          return (
            <li key={id} style={STEP}>
              <StepMarker state={stateOf(n, vm.step)} n={n} />
              <span style={STEP_TEXT}>
                <span style={STEP_TITLE}>
                  {t(`client.connect.steps.${id}.title`)}
                </span>
                <span style={CAPTION}>
                  {t(`client.connect.steps.${id}.caption`)}
                </span>
              </span>
            </li>
          );
        })}
      </ol>
      <Panel surface="phone">
        <p style={PARAGRAPH}>{t("client.connect.note")}</p>
      </Panel>
    </PhoneShell>
  );
}
