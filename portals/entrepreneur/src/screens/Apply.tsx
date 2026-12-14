import { t } from "@signal-story/i18n";
import {
  Button,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import type { MouseEvent } from "react";
import type { ApplyVm } from "./Apply.vm.ts";
import { EntryTitle } from "./EntryTitle.tsx";

export type ApplyScreenProps = {
  vm: ApplyVm;
  /** "Apply" calls this on a click. The router passes its own navigation and prevents the page load; without it the button is a plain link. */
  onApply?: (event: MouseEvent<HTMLElement>) => void;
  /** "I already work with Signal Story" calls this on a click, the same way. */
  onSignIn?: (event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/Main: what you earn in three lines, then Apply, or sign in if you already work with us. */
export function ApplyScreen({ vm, onApply, onSignIn }: ApplyScreenProps) {
  const points = [
    {
      id: "steps",
      text: t("entrepreneur.apply.points.steps", {
        stepPercent: vm.stepPercent,
        maxPercent: vm.maxPercent,
      }),
    },
    {
      id: "support",
      text: t("entrepreneur.apply.points.support", {
        supportPay: vm.supportPay,
      }),
    },
    { id: "phone", text: t("entrepreneur.apply.points.phone") },
  ];
  return (
    <PhoneShell
      topBar={<PhoneTopBar />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={vm.applyHref}
            onClick={onApply}
          >
            {t("entrepreneur.apply.apply")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            href={vm.signInHref}
            onClick={onSignIn}
          >
            {t("entrepreneur.apply.signIn")}
          </Button>
        </StickyFooter>
      }
    >
      <EntryTitle
        gap={10}
        title={t("entrepreneur.apply.title")}
        lede={t("entrepreneur.apply.lede")}
      />
      <TickList items={points} />
    </PhoneShell>
  );
}
