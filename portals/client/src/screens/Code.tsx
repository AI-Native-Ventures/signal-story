import { t } from "@signal-story/i18n";
import {
  Button,
  OtpField,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  useEffect,
  useState,
} from "react";
import type { CodeVm } from "./Code.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  fontWeight: "var(--ss-type-phone-lede-weight)",
  color: "var(--ss-color-muted)",
};

/**
 * Seconds left before the owner may ask for a new code. Starts at `seconds`, counts down once a second and stops at 0.
 * A new send restarts it from `seconds`: that is a new `seconds` value, or the same value with a moved `stamp`
 * (the caller increments the stamp on every send, because a resend often returns 30 again).
 */
export function useCountdown(seconds: number, stamp?: number): number {
  const key = `${stamp ?? ""}:${seconds}`;
  const [seen, setSeen] = useState(key);
  const [left, setLeft] = useState(seconds);
  if (seen !== key) {
    setSeen(key);
    setLeft(seconds);
  }
  const running = seen === key && left > 0;
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(
      () => setLeft((value) => Math.max(0, value - 1)),
      1000,
    );
    return () => clearInterval(timer);
  }, [running]);
  return seen === key ? left : seconds;
}

export type CodeScreenProps = {
  vm: CodeVm;
  /** Continue was pressed with all six digits. */
  onContinue?: (code: string) => void;
  /** "Send a new code" was pressed (only possible once the countdown is over). */
  onResend?: () => void;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/Code (board "Enter your code"): six boxes for the code sent on WhatsApp, Continue, a new code after a wait. */
export function CodeScreen({
  vm,
  onContinue,
  onResend,
  onBack,
}: CodeScreenProps) {
  // What the owner has typed. It starts from the view model and takes a new view model's code when that changes.
  const [seen, setSeen] = useState(vm.code);
  const [typed, setTyped] = useState(vm.code);
  if (seen !== vm.code) {
    setSeen(vm.code);
    setTyped(vm.code);
  }
  const waiting = useCountdown(vm.retryAfterSeconds, vm.resendStamp);
  const complete = typed.length === 6;
  return (
    <PhoneShell topBar={<PhoneTopBar backHref={vm.backHref} onBack={onBack} />}>
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.code.title")}</PageTitle>
        <p style={LEDE}>{t("client.code.intro", { phone: vm.phone })}</p>
      </div>
      <OtpField
        value={typed}
        onChange={setTyped}
        status={vm.problem === undefined ? "default" : "error"}
        error={
          vm.problem === undefined
            ? undefined
            : t(`client.code.problem.${vm.problem}`)
        }
      />
      <Button
        size="phone-56"
        variant="primary"
        softDisabled={!complete}
        onClick={() => {
          if (!complete) return;
          onContinue?.(typed);
        }}
      >
        {t("client.code.continue")}
      </Button>
      <Button
        size="phone-text"
        variant="ghost"
        fullWidth
        disabled={waiting > 0}
        onClick={() => {
          if (waiting > 0) return;
          onResend?.();
        }}
      >
        {waiting > 0
          ? t("client.code.resendWait", { seconds: waiting })
          : t("client.code.resend")}
      </Button>
    </PhoneShell>
  );
}
