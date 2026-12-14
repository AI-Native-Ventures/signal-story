import { t } from "@signal-story/i18n";
import { Button, PhoneField, PhoneShell, StickyFooter } from "@signal-story/ui";
import { useState } from "react";
import type { ChangeNumberSend, ChangeNumberVm } from "./ChangeNumber.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

export type ChangeNumberScreenProps = {
  vm: ChangeNumberVm;
  /** Send the code was tapped with a new number typed. */
  onSendCode?: (body: ChangeNumberSend) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneurs/ChangeNumber: the number she has now, the new WhatsApp number, code to the new one. */
export function ChangeNumberScreen({
  vm,
  onSendCode,
  onNavigate,
}: ChangeNumberScreenProps) {
  const [edits, setEdits] = useState<Partial<ChangeNumberSend>>({});
  const currentNumber = edits.currentNumber ?? vm.currentNumber;
  const newNumber = edits.newNumber ?? vm.newNumber;
  const ready = newNumber.trim() !== "";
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
            softDisabled={!ready}
            onClick={() => {
              if (ready)
                onSendCode?.({
                  currentNumber: currentNumber.trim(),
                  newNumber: newNumber.trim(),
                });
            }}
          >
            {t("entrepreneur.change-number.send")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.change-number.title")}
        lede={t("entrepreneur.change-number.lede")}
        large
      />
      <PhoneField
        label={t("entrepreneur.change-number.now")}
        type="tel"
        value={currentNumber}
        onChange={(value) => setEdits((e) => ({ ...e, currentNumber: value }))}
      />
      <PhoneField
        label={t("entrepreneur.change-number.newNumber")}
        type="tel"
        placeholder={t("entrepreneur.change-number.newPlaceholder")}
        value={newNumber}
        onChange={(value) => setEdits((e) => ({ ...e, newNumber: value }))}
      />
    </PhoneShell>
  );
}
