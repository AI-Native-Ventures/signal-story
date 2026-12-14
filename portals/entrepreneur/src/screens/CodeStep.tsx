import { t } from "@signal-story/i18n";
import {
  Button,
  Notice,
  OtpField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { useEffect, useRef } from "react";
import type { MouseEvent } from "react";
import { type CodeStepVm, canContinue, tick, typeCode } from "./CodeStep.vm.ts";
import { EntryTitle } from "./EntryTitle.tsx";

export type CodeStepProps = {
  vm: CodeStepVm;
  /** Called with the next view model on every typing and paste. */
  onChange?: (next: CodeStepVm) => void;
  /** Continue calls this. It is never called before all six digits are in, or while the code is being checked. */
  onContinue?: () => void;
  /** "Send it again" calls this. It is never called while the countdown runs. */
  onResend?: () => void;
  /**
   * Called once a second while the countdown runs (`vm.resendIn` above 0). The owner of the view model answers with
   * `tick(vm)`. Left out, the screen ticks through `onChange` itself, so the countdown cannot freeze when a route
   * forgets it; with neither `onTick` nor `onChange` it stands still (the harness draws it so).
   */
  onTick?: () => void;
  /** The back arrow calls this on a click, as in the other entry screens. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** Put the cursor in the first empty box when the page opens. The app sets it, the harness does not. */
  autoFocus?: boolean;
};

/**
 * "Enter your code": six boxes, Continue, and "Send it again" that waits out the server's gap with a countdown. The page
 * of entrepreneur/Code (apply) and entrepreneur/SignCode (sign in).
 */
export function CodeStep({
  vm,
  onChange,
  onContinue,
  onResend,
  onTick,
  onBack,
  autoFocus = false,
}: CodeStepProps) {
  const counting = vm.resendIn > 0;
  // The newest callback and view model, so a parent that makes new ones on every render does not restart the second
  // or tick from a stale countdown.
  const latestTick = useRef(onTick);
  latestTick.current = onTick;
  const latestChange = useRef(onChange);
  latestChange.current = onChange;
  const latestVm = useRef(vm);
  latestVm.current = vm;
  useEffect(() => {
    if (!counting) return;
    const timer = setInterval(() => {
      if (latestTick.current) latestTick.current();
      else latestChange.current?.(tick(latestVm.current));
    }, 1000);
    return () => clearInterval(timer);
  }, [counting]);

  return (
    <PhoneShell
      topBar={<PhoneTopBar backHref={vm.backHref} onBack={onBack} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            softDisabled={!canContinue(vm)}
            loading={vm.checking}
            onClick={() => onContinue?.()}
          >
            {t("entrepreneur.code-step.continue")}
          </Button>
        </StickyFooter>
      }
    >
      <EntryTitle
        gap={8}
        title={t("entrepreneur.code-step.title")}
        lede={t("entrepreneur.code-step.sentTo", { cell: vm.cell })}
      />
      {vm.problem === "too_many" || vm.problem === "network" ? (
        <Notice surface="phone" tone="danger">
          {t(`entrepreneur.code-step.problem.${vm.problem}`)}
        </Notice>
      ) : null}
      <OtpField
        value={vm.code}
        disabled={vm.checking}
        status={vm.problem === "wrong_code" ? "error" : "default"}
        error={
          vm.problem === "wrong_code"
            ? t("entrepreneur.code-step.problem.wrong_code")
            : undefined
        }
        autoFocus={autoFocus}
        onChange={(next) => onChange?.(typeCode(vm, next))}
      />
      <Button
        size="phone-text"
        variant="ghost"
        disabled={counting}
        onClick={() => onResend?.()}
      >
        {counting
          ? t("entrepreneur.code-step.againIn", { seconds: vm.resendIn })
          : t("entrepreneur.code-step.again")}
      </Button>
    </PhoneShell>
  );
}
