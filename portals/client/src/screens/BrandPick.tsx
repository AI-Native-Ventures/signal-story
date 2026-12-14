import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  LogoPreview,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  VisuallyHidden,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { BrandPickVm, LogoOptionId } from "./BrandPick.vm.ts";
import { useChoice } from "./phoneState.ts";
import { LEDE_SMALL, PARAGRAPH_BOLD, TITLE_BLOCK_6 } from "./phoneText.ts";

/** Where the back arrow goes (the brand page) and where "Ask for changes" goes (the change request). */
const BACK_HREF = "/brand";
const CHANGES_HREF = "/change";

const CHOICES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 16,
  border: 0,
  margin: 0,
  padding: 0,
  minWidth: 0,
};
/** The library's compact card stacks its children 10 apart: the board draws 8, so the card holds one stack of its own. */
const CARD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const LABEL: CSSProperties = {
  ...PARAGRAPH_BOLD,
  lineHeight: "normal",
  padding: "0 6px",
};

export type BrandPickScreenProps = {
  vm: BrandPickVm;
  /** The owner picked one of the ideas. */
  onPick?: (id: LogoOptionId) => void;
  /** "Use option A" was pressed, with the idea that is picked. */
  onUse?: (id: LogoOptionId) => void;
  /** The back arrow calls this on a click. The router navigates (and prevents the page load) here. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** "Ask for changes" calls this on a click. */
  onChanges?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/BrandPick: three logo ideas to pick from, or a way to ask for changes. */
export function BrandPickScreen({
  vm,
  onPick,
  onUse,
  onBack,
  onChanges,
}: BrandPickScreenProps) {
  const [pick, choose] = useChoice<LogoOptionId>(vm.pick);
  const letter = pick.toUpperCase();
  return (
    <PhoneShell
      bodyGap={16}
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
            onClick={() => onUse?.(pick)}
          >
            {t("client.brand-pick.use", { letter })}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={CHANGES_HREF}
            onClick={onChanges}
          >
            {t("client.brand-pick.changes")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK_6}>
        <PageTitle surface="phone">{t("client.brand-pick.title")}</PageTitle>
        <p style={LEDE_SMALL}>
          {t("client.brand-pick.lede", { name: vm.businessName })}
        </p>
      </div>
      <fieldset style={CHOICES}>
        <legend>
          <VisuallyHidden>{t("client.brand-pick.optionsLabel")}</VisuallyHidden>
        </legend>
        {vm.options.map((option) => {
          const optionLetter = option.id.toUpperCase();
          const selected = option.id === pick;
          return (
            <ChoiceCard
              key={option.id}
              variant="compact"
              selected={selected}
              onChange={() => {
                choose(option.id);
                onPick?.(option.id);
              }}
            >
              <span style={CARD}>
                <LogoPreview
                  size="option"
                  name={option.name}
                  tagline={option.tagline}
                  background={option.background}
                  color={option.color}
                  lettering={option.lettering}
                />
                <span style={LABEL}>
                  {selected
                    ? t("client.brand-pick.optionPicked", {
                        letter: optionLetter,
                      })
                    : t("client.brand-pick.option", { letter: optionLetter })}
                </span>
              </span>
            </ChoiceCard>
          );
        })}
      </fieldset>
    </PhoneShell>
  );
}
