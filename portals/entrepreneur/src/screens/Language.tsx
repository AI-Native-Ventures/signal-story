import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  Panel,
  PhoneShell,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useState } from "react";
import type { LanguageOption, LanguageVm } from "./Language.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const OPTIONS: CSSProperties = {
  ...COLUMN,
  gap: "var(--ss-space-10)",
};
const NOTE_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

/**
 * A language's name: the portal's own words for its code when it has them, else the server's name for it, so a
 * new language still shows a name instead of failing.
 */
export function languageName(option: LanguageOption): string {
  try {
    return t(`entrepreneur.language.option.${option.code}`);
  } catch {
    return option.name;
  }
}

export type LanguageScreenProps = {
  vm: LanguageVm;
  /** Save was tapped with the language on screen. */
  onSave?: (body: { language: string }) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Language: the app and messages language, picked from the choices, each in its own language. */
export function LanguageScreen({
  vm,
  onSave,
  onNavigate,
}: LanguageScreenProps) {
  const [picked, setPicked] = useState<string | null>(null);
  const language =
    vm.options.find((o) => o.code === picked)?.code ??
    vm.options.find((o) => o.code === vm.language)?.code ??
    vm.options[0]?.code;
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.account}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            softDisabled={language === undefined}
            onClick={() => {
              if (language !== undefined) onSave?.({ language });
            }}
          >
            {t("entrepreneur.language.save")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.language.title")}
        lede={t("entrepreneur.language.lede")}
        large
      />
      <div style={OPTIONS}>
        {vm.options.map((option) => (
          <ChoiceCard
            key={option.code}
            selected={option.code === language}
            onChange={() => setPicked(option.code)}
          >
            <ChoiceCardText title={languageName(option)} />
          </ChoiceCard>
        ))}
      </div>
      <Panel surface="phone">
        <span style={NOTE_TEXT}>{t("entrepreneur.language.note")}</span>
      </Panel>
    </PhoneShell>
  );
}
