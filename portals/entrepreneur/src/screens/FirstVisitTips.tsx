import { t } from "@signal-story/i18n";
import { CoachMark } from "@signal-story/ui";
import { useEffect, useRef, useState } from "react";
import { CallRows } from "./CallRow.tsx";
import { CallsFrame, type OpenLink } from "./CallsFrame.tsx";
import {
  type FirstVisitTipsVm,
  TIP_COVER_TOPS,
  TIP_STEPS,
  showCallsTour,
} from "./FirstVisitTips.vm.ts";

export type FirstVisitTipsScreenProps = {
  vm: FirstVisitTipsVm;
  /** She skipped the tour or finished it. The app posts /api/ss/team/tips/seen. Called once. */
  onSeen?: () => void;
  onOpen?: OpenLink;
};

const TOUR_ATTRIBUTE = "data-calls-tour";
const STEPS = ["first", "reason", "callBacks", "done"] as const;

/**
 * entrepreneur/Tip: the calls list on her first visit, with a tour on top: where to start, what the label means, and where
 * call backs and finished businesses go. Skip, or the last step's Done, records the tour as seen and it never shows again.
 */
export function FirstVisitTipsScreen({
  vm,
  onSeen,
  onOpen,
}: FirstVisitTipsScreenProps) {
  const [step, setStep] = useState(1);
  const [closed, setClosed] = useState(false);
  const reported = useRef(false);

  const finish = () => {
    setClosed(true);
    if (reported.current) return;
    reported.current = true;
    onSeen?.();
  };
  const next = () => {
    if (step >= TIP_STEPS) finish();
    else setStep(step + 1);
  };

  const open = showCallsTour(vm) && !closed;
  // Focus lands on the card itself (a dialog read from its title), not on Skip: a ring on a button nobody pressed is not
  // on the board. Tab still goes to Skip and Next. The modal layer has already focused the first button when this runs.
  useEffect(() => {
    if (open)
      document.querySelector<HTMLElement>(`[${TOUR_ATTRIBUTE}]`)?.focus();
  }, [open]);

  const key = STEPS[step - 1] ?? "first";
  return (
    <>
      <CallsFrame chrome={vm.calls.chrome} tab="to_call" onOpen={onOpen}>
        <CallRows rows={vm.calls.rows} onOpen={onOpen} />
      </CallsFrame>
      <CoachMark
        open={open}
        {...{ [TOUR_ATTRIBUTE]: "" }}
        step={step}
        total={TIP_STEPS}
        title={t(`entrepreneur.first-visit-tips.${key}.title`)}
        top={TIP_COVER_TOPS[step - 1]}
        onSkip={finish}
        onNext={next}
      >
        {t(`entrepreneur.first-visit-tips.${key}.text`)}
      </CoachMark>
    </>
  );
}
