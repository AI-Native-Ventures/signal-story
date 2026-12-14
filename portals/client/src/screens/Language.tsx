import { t } from "@signal-story/i18n";
import {
  ChoiceCard,
  ChoiceCardText,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { ClientLanguage } from "./Account.vm.ts";
import type { LanguageVm } from "./Language.vm.ts";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import { useChoice } from "./phoneState.ts";
import { LEDE, PARAGRAPH, TITLE_BLOCK } from "./phoneText.ts";

/** Where the back arrow goes: the account page. */
const BACK_HREF = "/account";

const CHOICES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
  border: 0,
  margin: 0,
  padding: 0,
  minWidth: 0,
};
const LANGUAGES: readonly ClientLanguage[] = ["en", "fr"];

export type LanguageScreenProps = {
  vm: LanguageVm;
  /** The owner picked a language. The app saves it and sends the view model back with it. */
  onPick?: (language: ClientLanguage) => void;
  /** The back arrow calls this on a click. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/Language: English or French, for the app and for the messages we send. */
export function LanguageScreen({
  vm,
  onPick,
  onBack,
  onTab,
}: LanguageScreenProps) {
  const [language, choose] = useChoice<ClientLanguage>(vm.language);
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
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.language.title")}</PageTitle>
        <p style={LEDE}>{t("client.language.lede")}</p>
      </div>
      <fieldset style={CHOICES}>
        <legend>
          <VisuallyHidden>{t("client.language.choicesLabel")}</VisuallyHidden>
        </legend>
        {LANGUAGES.map((code) => (
          <ChoiceCard
            key={code}
            selected={language === code}
            onChange={() => {
              choose(code);
              onPick?.(code);
            }}
          >
            <ChoiceCardText
              title={
                code === "en"
                  ? t("client.language.en")
                  : t("client.language.fr")
              }
            />
          </ChoiceCard>
        ))}
      </fieldset>
      <Panel surface="phone">
        <p style={PARAGRAPH}>{t("client.language.note")}</p>
      </Panel>
    </PhoneShell>
  );
}
