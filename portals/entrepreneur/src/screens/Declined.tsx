import { t } from "@signal-story/i18n";
import {
  Button,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { type DeclinedVm, dayOf, firstName } from "./Declined.vm.ts";
import { EntryTitle } from "./EntryTitle.tsx";

// The panel's one sentence is 16 over 23 on the board: the only token with those numbers is the phone bubble role.
const SENTENCE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-bubble-size)",
  lineHeight: "var(--ss-type-phone-bubble-line-height)",
};

export type DeclinedScreenProps = {
  vm: DeclinedVm;
  /** "Hear a good example" calls this. */
  onExample?: () => void;
};

/** The day as the page shows it, "8 January", or null when the day is not a real one. */
function dayText(iso: string): string | null {
  const parts = dayOf(iso);
  if (parts === null) return null;
  return t("entrepreneur.declined.day", {
    day: parts.day,
    month: t(`entrepreneur.declined.month.${parts.month}`),
  });
}

/** entrepreneur/Declined: not this time, why, and the day they may apply again. */
export function DeclinedScreen({ vm, onExample }: DeclinedScreenProps) {
  const thanks = t("entrepreneur.declined.thanks", {
    firstName: firstName(vm.name),
  });
  const reason = vm.reason.trim();
  const again = dayText(vm.applyAgainFrom);
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.name} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-44"
            variant="secondary"
            fullWidth
            onClick={() => onExample?.()}
          >
            {t("entrepreneur.declined.example")}
          </Button>
        </StickyFooter>
      }
    >
      <EntryTitle
        gap={12}
        title={t("entrepreneur.declined.title")}
        lede={reason === "" ? thanks : `${thanks} ${reason}`}
      />
      {again === null ? null : (
        <Panel surface="phone">
          <span style={SENTENCE}>
            {t("entrepreneur.declined.againBefore")} <strong>{again}</strong>
            {t("entrepreneur.declined.againAfter")}
          </span>
        </Panel>
      )}
    </PhoneShell>
  );
}
