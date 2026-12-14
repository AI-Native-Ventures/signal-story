import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import type { PostSettingsVm, PostingMode } from "./PostSettings.vm.ts";

const TITLE_ID = "post-settings-title";
const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const SUB: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};
// A fieldset names the group; its own border, padding and margin are taken off.
const CARDS: CSSProperties = {
  border: 0,
  margin: 0,
  padding: 0,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: 10,
};
const NOTE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-ink)",
};

export type PostSettingsScreenProps = {
  vm: PostSettingsVm;
  /** The owner tapped Save with this mode chosen. */
  onSave?: (mode: PostingMode) => void;
};

/**
 * client/PostSettings: two choice cards, Post on the day and Wait for my OK, a note on what waiting means, and Save. The
 * chosen card follows the saved mode in the view model: when it changes (a save came back, another phone), the choice
 * is reset to it.
 */
export function PostSettingsScreen({ vm, onSave }: PostSettingsScreenProps) {
  const [picked, setPicked] = useState<PostingMode>(vm.mode);
  const [seen, setSeen] = useState<PostingMode>(vm.mode);
  if (seen !== vm.mode) {
    setSeen(vm.mode);
    setPicked(vm.mode);
  }
  return (
    <PhoneShell
      topBar={<PhoneTopBar backHref={vm.backHref} meta={vm.business} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            loading={vm.saving}
            onClick={() => onSave?.(picked)}
          >
            {t("client.post-settings.save")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone" id={TITLE_ID}>
          {t("client.post-settings.title")}
        </PageTitle>
        <p style={SUB}>{t("client.post-settings.sub")}</p>
      </div>
      <fieldset aria-labelledby={TITLE_ID} style={CARDS}>
        <ChoiceCard
          selected={picked === "on_the_day"}
          onChange={() => setPicked("on_the_day")}
        >
          <ChoiceCardText
            title={t("client.post-settings.onTheDay.title")}
            detail={t("client.post-settings.onTheDay.detail")}
          />
        </ChoiceCard>
        <ChoiceCard
          selected={picked === "wait_for_ok"}
          onChange={() => setPicked("wait_for_ok")}
        >
          <ChoiceCardText
            title={t("client.post-settings.waitForOk.title")}
            detail={t("client.post-settings.waitForOk.detail")}
          />
        </ChoiceCard>
      </fieldset>
      <Panel surface="phone">
        <p style={NOTE}>{t("client.post-settings.note")}</p>
      </Panel>
    </PhoneShell>
  );
}
